//! Decodificador H.264 de Windows (Media Foundation). Entrega cuadros BGR.
use std::arch::x86_64::*;
use std::mem::ManuallyDrop;
use windows::core::{Interface, Result};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::{Direct3D::*, Direct3D11::*};
use windows::Win32::{Media::MediaFoundation::*, System::Com::*};

pub struct Decoder {
    mft: IMFTransform,
    width: usize,
    height: usize,
    /// true si decodifica la placa de video.
    pub gpu: bool,
}

impl Decoder {
    pub fn new(width: usize, height: usize) -> Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
            let t: IMFTransform = CoCreateInstance(&CMSH264DecoderMFT, None, CLSCTX_INPROC_SERVER)?;
            t.GetAttributes()?.SetUINT32(&MF_LOW_LATENCY, 1)?;
            let gpu = enable_gpu(&t).is_ok();
            let input = MFCreateMediaType()?;
            input.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            input.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
            input.SetUINT64(&MF_MT_FRAME_SIZE, (width as u64) << 32 | height as u64)?;
            t.SetInputType(0, &input, 0)?;
            let d = Self { mft: t, width, height, gpu };
            d.set_output()?;
            Ok(d)
        }
    }

    unsafe fn set_output(&self) -> Result<()> {
        for i in 0.. {
            let ty = self.mft.GetOutputAvailableType(0, i)?;
            if ty.GetGUID(&MF_MT_SUBTYPE)? == MFVideoFormat_NV12 {
                return self.mft.SetOutputType(0, &ty, 0);
            }
        }
        unreachable!()
    }

    /// Decodifica un paquete. Devuelve true si `bgr` recibió un cuadro nuevo.
    pub fn decode(&self, data: &[u8], bgr: &mut [u8], wanted: bool) -> Result<bool> {
        unsafe {
            let buf = MFCreateMemoryBuffer(data.len() as u32)?;
            let mut p = std::ptr::null_mut();
            buf.Lock(&mut p, None, None)?;
            std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
            buf.Unlock()?;
            buf.SetCurrentLength(data.len() as u32)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buf)?;
            self.mft.ProcessInput(0, &sample, 0)?;

            let mut got = false;
            loop {
                // Con la placa de video, el decodificador trae sus propias muestras.
                let info = self.mft.GetOutputStreamInfo(0)?;
                let out = if info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32 != 0 {
                    None
                } else {
                    let s = MFCreateSample()?;
                    s.AddBuffer(&MFCreateMemoryBuffer(info.cbSize)?)?;
                    Some(s)
                };
                let mut o = [MFT_OUTPUT_DATA_BUFFER {
                    pSample: ManuallyDrop::new(out),
                    ..Default::default()
                }];
                let mut status = 0;
                let r = self.mft.ProcessOutput(0, &mut o, &mut status);
                let out = ManuallyDrop::take(&mut o[0].pSample);
                drop(ManuallyDrop::take(&mut o[0].pEvents));
                match r {
                    Ok(()) => {
                        if let (true, Some(s)) = (wanted, out) {
                            self.convert(&s, bgr)?;
                            got = true;
                        }
                    }
                    Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(got),
                    Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => self.set_output()?,
                    Err(e) => return Err(e),
                }
            }
        }
    }

    unsafe fn convert(&self, sample: &IMFSample, bgr: &mut [u8]) -> Result<()> {
        let ty = self.mft.GetOutputCurrentType(0)?;
        let w = (ty.GetUINT64(&MF_MT_FRAME_SIZE)? >> 32) as usize;
        let buf = sample.ConvertToContiguousBuffer()?;
        let (mut p, mut len) = (std::ptr::null_mut(), 0);
        buf.Lock(&mut p, None, Some(&mut len))?;
        // Buffer contiguo NV12: la altura real (con relleno) sale del largo.
        let h = len as usize * 2 / 3 / w;
        let src = std::slice::from_raw_parts(p, len as usize);
        if w >= self.width && h >= self.height && src.len() >= w * h * 3 / 2 {
            nv12_to_bgr(src, w, h, self.width, bgr);
        }
        buf.Unlock()
    }
}

/// Pide al decodificador que use la GPU (DXVA2 sobre Direct3D 11).
unsafe fn enable_gpu(t: &IMFTransform) -> Result<()> {
    let mut device = None;
    D3D11CreateDevice(
        None,
        D3D_DRIVER_TYPE_HARDWARE,
        HMODULE::default(),
        D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
        None,
        D3D11_SDK_VERSION,
        Some(&mut device),
        None,
        None,
    )?;
    let device: ID3D11Device = device.unwrap();
    let _ = device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
    let (mut token, mut manager) = (0, None);
    MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
    let manager = manager.unwrap();
    manager.ResetDevice(&device, token)?;
    t.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, manager.as_raw() as usize)
}

fn nv12_to_bgr(src: &[u8], stride: usize, h: usize, width: usize, bgr: &mut [u8]) {
    let simd = is_x86_feature_detected!("ssse3");
    for (y, row) in bgr.chunks_exact_mut(width * 3).enumerate() {
        let luma = &src[y * stride..][..width];
        let uv = &src[(h + y / 2) * stride..][..width];
        // SAFETY: se comprobó que el procesador tiene SSSE3.
        let done = if simd { unsafe { row_ssse3(luma, uv, row) } } else { 0 };
        // Lo que sobre (o todo, sin SSSE3) se convierte píxel por píxel.
        for x in done..width {
            let c = 298 * (luma[x] as i32 - 16) + 128;
            let d = uv[x & !1] as i32 - 128;
            let e = uv[x | 1] as i32 - 128;
            let px = &mut row[x * 3..x * 3 + 3];
            px[0] = ((c + 516 * d) >> 8).clamp(0, 255) as u8;
            px[1] = ((c - 100 * d - 208 * e) >> 8).clamp(0, 255) as u8;
            px[2] = ((c + 409 * e) >> 8).clamp(0, 255) as u8;
        }
    }
}

/// Máscara para ubicar un canal (0 = B, 1 = G, 2 = R) en uno de los
/// tres bloques de 16 bytes que forman 16 píxeles BGR.
const fn mask(block: usize, channel: usize) -> [u8; 16] {
    let mut m = [0x80u8; 16];
    let mut k = 0;
    while k < 16 {
        let j = block * 16 + k;
        if j % 3 == channel {
            m[k] = (j / 3) as u8;
        }
        k += 1;
    }
    m
}

const MASKS: [[[u8; 16]; 3]; 3] = [
    [mask(0, 0), mask(0, 1), mask(0, 2)],
    [mask(1, 0), mask(1, 1), mask(1, 2)],
    [mask(2, 0), mask(2, 1), mask(2, 2)],
];

/// Convierte de a 16 píxeles. Devuelve cuántos píxeles convirtió.
#[target_feature(enable = "ssse3")]
unsafe fn row_ssse3(luma: &[u8], uv: &[u8], bgr: &mut [u8]) -> usize {
    let n = luma.len().min(uv.len()).min(bgr.len() / 3) & !15;
    let zero = _mm_setzero_si128();
    // Mismos coeficientes que la versión simple, en punto fijo.
    let k = |c: i16| _mm_set1_epi16(c << 4);
    for x in (0..n).step_by(16) {
        let y = _mm_loadu_si128(luma.as_ptr().add(x).cast());
        let c = _mm_loadu_si128(uv.as_ptr().add(x).cast());
        let center = _mm_set1_epi16(128);
        let d = _mm_slli_epi16(_mm_sub_epi16(_mm_and_si128(c, _mm_set1_epi16(255)), center), 7);
        let e = _mm_slli_epi16(_mm_sub_epi16(_mm_srli_epi16(c, 8), center), 7);
        // Cada par U/V vale para dos píxeles.
        let db = _mm_mulhrs_epi16(d, k(516));
        let dg = _mm_add_epi16(_mm_mulhrs_epi16(d, k(100)), _mm_mulhrs_epi16(e, k(208)));
        let dr = _mm_mulhrs_epi16(e, k(409));

        let scale = |v: __m128i| {
            let v = _mm_slli_epi16(_mm_sub_epi16(v, _mm_set1_epi16(16)), 7);
            _mm_add_epi16(_mm_mulhrs_epi16(v, k(298)), _mm_set1_epi16(8))
        };
        let lo = scale(_mm_unpacklo_epi8(y, zero));
        let hi = scale(_mm_unpackhi_epi8(y, zero));
        let pack = |a: __m128i, b: __m128i| {
            _mm_packus_epi16(_mm_srai_epi16(a, 4), _mm_srai_epi16(b, 4))
        };
        let b = pack(
            _mm_add_epi16(lo, _mm_unpacklo_epi16(db, db)),
            _mm_add_epi16(hi, _mm_unpackhi_epi16(db, db)),
        );
        let g = pack(
            _mm_sub_epi16(lo, _mm_unpacklo_epi16(dg, dg)),
            _mm_sub_epi16(hi, _mm_unpackhi_epi16(dg, dg)),
        );
        let r = pack(
            _mm_add_epi16(lo, _mm_unpacklo_epi16(dr, dr)),
            _mm_add_epi16(hi, _mm_unpackhi_epi16(dr, dr)),
        );

        for (i, m) in MASKS.iter().enumerate() {
            let place = |v: __m128i, m: &[u8; 16]| {
                _mm_shuffle_epi8(v, _mm_loadu_si128(m.as_ptr().cast()))
            };
            let out = _mm_or_si128(_mm_or_si128(place(b, &m[0]), place(g, &m[1])), place(r, &m[2]));
            _mm_storeu_si128(bgr.as_mut_ptr().add(x * 3 + i * 16).cast(), out);
        }
    }
    n
}