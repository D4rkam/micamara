//! Envoltorio seguro sobre softcam.dll (la cámara virtual DirectShow).

use std::error::Error;
use std::ffi::c_void;

use libloading::Library;

type Handle = *mut c_void;
type Create = unsafe extern "C" fn(i32, i32, f32) -> Handle;
type Delete = unsafe extern "C" fn(Handle);
type Send = unsafe extern "C" fn(Handle, *const c_void);
type IsConnected = unsafe extern "C" fn(Handle) -> bool;

/// Compilación normal: la DLL está junto al ejecutable.
#[cfg(not(feature = "embed"))]
fn dll_path() -> Result<std::path::PathBuf, Box<dyn Error>> {
    Ok(std::env::current_exe()?.with_file_name("softcam.dll"))
}

/// Un solo .exe: la primera vez copia la DLL a AppData y la registra.
#[cfg(feature = "embed")]
fn dll_path() -> Result<std::path::PathBuf, Box<dyn Error>> {
    use std::os::windows::process::CommandExt;

    const DLL: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/dist/softcam.dll"));
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // Pide permiso de administrador solo para regsvr32.
    const REGISTER: &str = "$ErrorActionPreference = 'Stop'; \
        $p = Start-Process regsvr32.exe -ArgumentList '/s', ([char]34 + $env:MICAMARA_DLL + [char]34) \
        -Verb RunAs -Wait -PassThru; exit $p.ExitCode";

    let dir = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("falta LOCALAPPDATA")?)
        .join("MiCamara");
    let path = dir.join("softcam.dll");
    // No se compara el contenido: cada compilación cambia los bytes y la DLL
    // puede estar en uso por Discord u otro programa. Si algún día cambia la
    // versión de softcam, hay que cambiar también este nombre o carpeta.
    if path.exists() {
        return Ok(path);
    }
    std::fs::create_dir_all(&dir)?;
    std::fs::write(&path, DLL)?;
    let status = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-Command", REGISTER])
        .env("MICAMARA_DLL", &path)
        .creation_flags(CREATE_NO_WINDOW)
        .status()?;
    if !status.success() {
        // Se borra para volver a intentarlo la próxima vez.
        let _ = std::fs::remove_file(&path);
        return Err("no se pudo registrar la cámara: aceptá el permiso de administrador".into());
    }
    Ok(path)
}

pub struct Camera {
    handle: Handle,
    frame_len: usize,
    delete: Delete,
    send: Send,
    is_connected: IsConnected,
    // Mantiene la DLL cargada mientras existan los punteros de arriba.
    _lib: Library,
}

impl Camera {
    pub fn new(width: i32, height: i32, fps: f32) -> Result<Self, Box<dyn Error>> {
        let dll = dll_path()?;

        // SAFETY: las firmas coinciden con las declaradas en softcam.h.
        unsafe {
            let lib = Library::new(&dll)
                .map_err(|e| format!("no pude cargar {}: {e}", dll.display()))?;
            let create: Create = *lib.get(b"scCreateCamera\0")?;
            let delete: Delete = *lib.get(b"scDeleteCamera\0")?;
            let send: Send = *lib.get(b"scSendFrame\0")?;
            let is_connected: IsConnected = *lib.get(b"scIsConnected\0")?;

            let handle = create(width, height, fps);
            if handle.is_null() {
                return Err("no se pudo crear la cámara (¿el programa ya está abierto?)".into());
            }

            Ok(Self {
                handle,
                frame_len: (width * height * 3) as usize,
                delete,
                send,
                is_connected,
                _lib: lib,
            })
        }
    }

    pub fn is_connected(&self) -> bool {
        // SAFETY: el handle es válido hasta que se ejecuta drop.
        unsafe { (self.is_connected)(self.handle) }
    }

    /// Envía un cuadro BGR de 24 bits. Espera lo necesario para respetar los fps.
    pub fn send(&mut self, frame: &[u8]) {
        assert_eq!(frame.len(), self.frame_len, "tamaño de cuadro incorrecto");
        // SAFETY: el handle es válido y el buffer tiene el tamaño esperado.
        unsafe { (self.send)(self.handle, frame.as_ptr().cast()) }
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        // SAFETY: el handle se libera una sola vez.
        unsafe { (self.delete)(self.handle) }
    }
}
