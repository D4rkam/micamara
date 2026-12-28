//! Micrófono: reproduce el audio del teléfono en VB-CABLE (waveOut, sin librerías extra).
use windows::core::PSTR;
use windows::Win32::Media::Audio::*;

const BUFFERS: usize = 12;
const CHUNK: usize = 1920; // 20 ms a 48 kHz, mono, 16 bits
const IN_QUEUE: u32 = 0x10; // WHDR_INQUEUE
const HDR: u32 = std::mem::size_of::<WAVEHDR>() as u32;

pub struct Speaker {
    device: HWAVEOUT,
    // En cajas: Windows necesita que las direcciones no cambien.
    slots: Vec<(Box<WAVEHDR>, Box<[u8; CHUNK]>)>,
}

impl Speaker {
    /// None si VB-CABLE no está instalado o no se puede abrir.
    pub fn open() -> Option<Self> {
        unsafe {
            let id = (0..waveOutGetNumDevs()).find(|&id| {
                let mut caps = WAVEOUTCAPSW::default();
                let size = std::mem::size_of::<WAVEOUTCAPSW>() as u32;
                if waveOutGetDevCapsW(id as usize, &mut caps, size) != 0 {
                    return false;
                }
                let name = caps.szPname;
                String::from_utf16_lossy(&name).starts_with("CABLE Input")
            })?;
            let format = WAVEFORMATEX {
                wFormatTag: 1, // PCM
                nChannels: 1,
                nSamplesPerSec: 48_000,
                nAvgBytesPerSec: 96_000,
                nBlockAlign: 2,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            let mut device = HWAVEOUT::default();
            if waveOutOpen(Some(&mut device), id, &format, 0, 0, CALLBACK_NULL) != 0 {
                return None;
            }
            let mut speaker = Self { device, slots: Vec::new() };
            for _ in 0..BUFFERS {
                let mut data = Box::new([0u8; CHUNK]);
                let mut header = Box::new(WAVEHDR::default());
                header.lpData = PSTR(data.as_mut_ptr());
                header.dwBufferLength = CHUNK as u32;
                if waveOutPrepareHeader(device, &mut *header, HDR) != 0 {
                    return None;
                }
                speaker.slots.push((header, data));
            }
            Some(speaker)
        }
    }

    pub fn play(&mut self, pcm: &[u8]) {
        // Si se había vaciado, un colchón de 40 ms evita cortes.
        if (0..BUFFERS).all(|i| self.free(i)) {
            self.write(&[0; CHUNK]);
            self.write(&[0; CHUNK]);
        }
        for part in pcm.chunks(CHUNK) {
            self.write(part);
        }
    }

    fn free(&self, i: usize) -> bool {
        // Windows modifica las banderas desde otro hilo.
        let flags = unsafe { std::ptr::addr_of!(self.slots[i].0.dwFlags).read_volatile() };
        flags & IN_QUEUE == 0
    }

    /// Si no hay lugar se descarta, para que el retraso no se acumule.
    fn write(&mut self, part: &[u8]) {
        let Some(i) = (0..BUFFERS).find(|&i| self.free(i)) else { return };
        let (header, data) = &mut self.slots[i];
        data[..part.len()].copy_from_slice(part);
        header.dwBufferLength = part.len() as u32;
        unsafe {
            waveOutWrite(self.device, &mut **header, HDR);
        }
    }
}

impl Drop for Speaker {
    fn drop(&mut self) {
        unsafe {
            waveOutReset(self.device);
            for (header, _) in &mut self.slots {
                waveOutUnprepareHeader(self.device, &mut **header, HDR);
            }
            waveOutClose(self.device);
        }
    }
}
