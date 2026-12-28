//! Micrófono: reproduce el audio del teléfono en VB-CABLE (waveOut, sin librerías extra).
use windows::core::PSTR;
use windows::Win32::Media::Audio::*;

const BUFFERS: usize = 12;
const CHUNK: usize = 1920; // 20 ms a 48 kHz, mono, 16 bits
const IN_QUEUE: u32 = 0x10; // WHDR_INQUEUE
const HDR: u32 = std::mem::size_of::<WAVEHDR>() as u32;

/// Número del dispositivo "CABLE Input", si VB-CABLE está instalado.
fn cable() -> Option<u32> {
    (0..unsafe { waveOutGetNumDevs() }).find(|&id| {
        let mut caps = WAVEOUTCAPSW::default();
        let size = std::mem::size_of::<WAVEOUTCAPSW>() as u32;
        if unsafe { waveOutGetDevCapsW(id as usize, &mut caps, size) } != 0 {
            return false;
        }
        let name = caps.szPname;
        String::from_utf16_lossy(&name).starts_with("CABLE Input")
    })
}

#[cfg(not(feature = "embed"))]
pub fn offer_install() {}

/// Ofrece instalar VB-CABLE (incluido sin modificar) si falta.
#[cfg(feature = "embed")]
pub fn offer_install() {
    if cable().is_some() {
        return;
    }
    let Some(base) = std::env::var_os("LOCALAPPDATA") else { return };
    let dir = std::path::PathBuf::from(base).join("MiCamara");
    let declined = dir.join("sin-microfono");
    if declined.exists() {
        return;
    }
    let wants = crate::ui::ask(
        "¿Querés usar también el micrófono del teléfono?\n\n\
         Hace falta VB-CABLE, un programa de VB-Audio (www.vb-cable.com). \
         Es gratuito y se sostiene con donaciones.\n\n\
         Si aceptás, en la ventana que se abre tocá \"Install Driver\".",
    );
    let _ = std::fs::create_dir_all(&dir);
    if !wants {
        let _ = std::fs::write(declined, "");
        return;
    }
    match install() {
        Ok(()) => crate::ui::info(
            "Reiniciá la PC para terminar de instalar el micrófono.\n\n\
             Después, si no escuchás nada en la PC, volvé a elegir tus parlantes en Windows.",
        ),
        Err(e) => crate::ui::error(&format!("No pude instalar VB-CABLE: {e}")),
    }
}

#[cfg(feature = "embed")]
fn install() -> Result<(), Box<dyn std::error::Error>> {
    use std::os::windows::process::CommandExt;

    const PACK: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/dist/vbcable.zip"));
    const RUN: &str = "$ErrorActionPreference = 'Stop'; \
        Expand-Archive -LiteralPath (Join-Path $env:DIR 'vbcable.zip') -DestinationPath $env:DIR -Force; \
        Start-Process (Join-Path $env:DIR 'VBCABLE_Setup_x64.exe') -WorkingDirectory $env:DIR -Verb RunAs -Wait";

    let dir = std::env::temp_dir().join("micamara-vbcable");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("vbcable.zip"), PACK)?;
    let status = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-Command", RUN])
        .env("DIR", &dir)
        .creation_flags(0x0800_0000) // sin consola
        .status()?;
    if !status.success() {
        return Err("se canceló o falló el instalador".into());
    }
    Ok(())
}

pub struct Speaker {
    device: HWAVEOUT,
    // En cajas: Windows necesita que las direcciones no cambien.
    slots: Vec<(Box<WAVEHDR>, Box<[u8; CHUNK]>)>,
}

impl Speaker {
    /// None si VB-CABLE no está instalado o no se puede abrir.
    pub fn open() -> Option<Self> {
        unsafe {
            let id = cable()?;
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
