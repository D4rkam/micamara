//! Envoltorio seguro sobre softcam.dll (la cámara virtual DirectShow).

use std::error::Error;
use std::ffi::c_void;

use libloading::Library;

type Handle = *mut c_void;
type Create = unsafe extern "C" fn(i32, i32, f32) -> Handle;
type Delete = unsafe extern "C" fn(Handle);
type Send = unsafe extern "C" fn(Handle, *const c_void);
type IsConnected = unsafe extern "C" fn(Handle) -> bool;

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
        // Se busca la DLL solo junto al ejecutable.
        let dll = std::env::current_exe()?.with_file_name("softcam.dll");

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
