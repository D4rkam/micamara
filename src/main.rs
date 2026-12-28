// Sin consola: es una aplicación de ventana.
#![windows_subsystem = "windows"]

mod audio;
mod decoder;
mod softcam;
mod ui;

use decoder::Decoder;
use std::error::Error;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::time::Duration;

const PORT: u16 = 5000;
const SIZES: [(usize, usize); 3] = [(640, 360), (1280, 720), (1920, 1080)];

/// La cámara virtual y su tamaño. Solo puede existir una a la vez.
type Output = Option<(softcam::Camera, (usize, usize))>;

fn open_camera((w, h): (usize, usize)) -> Result<softcam::Camera, Box<dyn Error>> {
    // fps 0: cada cuadro se entrega apenas llega, sin demora extra.
    softcam::Camera::new(w as i32, h as i32, 0.0)
}

/// Archivo que recuerda la última calidad usada.
fn config_path() -> std::io::Result<std::path::PathBuf> {
    Ok(std::env::current_exe()?.with_file_name("calidad.txt"))
}

fn main() {
    // Sin consola, un panic cerraría el programa sin avisar.
    std::panic::set_hook(Box::new(|info| ui::error(&info.to_string())));
    if let Err(e) = run() {
        ui::error(&e.to_string());
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let listener = TcpListener::bind(("0.0.0.0", PORT))
        .map_err(|e| format!("No pude abrir el puerto {PORT} (¿MiCamara ya está abierta?): {e}"))?;
    // No envía nada: solo sirve para averiguar la IP local.
    let udp = UdpSocket::bind("0.0.0.0:0")?;
    udp.connect("8.8.8.8:80")?;
    let ip = udp.local_addr()?.ip();
    let code = qrcode::QrCode::new(format!("micamara://{ip}"))?;
    ui::run(ip.to_string(), code, move || {
        if let Err(e) = serve(listener) {
            ui::error(&e.to_string());
            std::process::exit(1);
        }
    })?;
    Ok(())
}

/// Hilo de video. La cámara se crea y se usa solo acá.
fn serve(listener: TcpListener) -> Result<(), Box<dyn Error>> {
    let saved = config_path()
        .and_then(std::fs::read_to_string)
        .ok()
        .and_then(|t| SIZES.into_iter().find(|(_, h)| h.to_string() == t.trim()))
        .unwrap_or((1280, 720));
    let mut camera: Output = Some((open_camera(saved)?, saved));
    audio::offer_install();

    for stream in listener.incoming() {
        if let Err(e) = receive(stream?, &mut camera) {
            ui::set(ui::Phase::Waiting, &format!("Desconectado: {e}"));
        }
    }
    Ok(())
}

/// Protocolo: 4 bytes de longitud (big endian) y luego el paquete H.264.
fn receive(mut stream: TcpStream, output: &mut Output) -> Result<(), Box<dyn Error>> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    // Saludo: "MCv1", ancho y alto (u16 big endian).
    let mut hello = [0u8; 8];
    stream.read_exact(&mut hello)?;
    let size = (
        u16::from_be_bytes([hello[4], hello[5]]) as usize,
        u16::from_be_bytes([hello[6], hello[7]]) as usize,
    );
    if !matches!(&hello[..4], b"MCv1" | b"MCv2") || !SIZES.contains(&size) {
        ui::show();
        return Err("versión de la app incompatible: actualizá el APK".into());
    }
    let changed = output.as_ref().map(|o| o.1) != Some(size);
    if changed {
        *output = None; // primero se libera la cámara anterior
        *output = Some((open_camera(size)?, size));
        let _ = config_path().and_then(|p| std::fs::write(p, size.1.to_string()));
    }
    let camera = &mut output.as_mut().ok_or("sin cámara")?.0;
    let decoder = Decoder::new(size.0, size.1)?;
    let mut frame = vec![0u8; size.0 * size.1 * 3];
    let mut packet = Vec::new();
    let mut in_use = None;
    // MCv2 agrega audio; las apps viejas (MCv1) siguen funcionando.
    let mut speaker = if &hello[..4] == b"MCv2" { audio::Speaker::open() } else { None };
    let mic = match (&hello[..4] == b"MCv2", speaker.is_some()) {
        (false, _) => "",
        (true, true) => " Micrófono: CABLE Output.",
        (true, false) => " Para el micrófono instalá VB-CABLE.",
    };
    let gpu = if decoder.gpu { "placa de video" } else { "procesador" };
    let note = if changed {
        ui::show();
        "Calidad nueva: apagá y prendé la cámara en Discord.".to_string()
    } else {
        format!("{}p, decodifica: {gpu}", size.1)
    };
    let note = format!("{}.{mic}", note.trim_end_matches('.'));
    loop {
        // Se avisa al teléfono solo cuando cambia.
        let now = camera.is_connected();
        if in_use != Some(now) {
            stream.write_all(&[now as u8])?;
            in_use = Some(now);
            let phase = if now { ui::Phase::Live } else { ui::Phase::Connected };
            ui::set(phase, &note);
        }
        let mut len = [0u8; 4];
        stream.read_exact(&mut len)?;
        let len = u32::from_be_bytes(len);
        // El bit más alto marca un paquete de audio.
        let is_audio = len & 0x8000_0000 != 0;
        let len = (len & 0x7FFF_FFFF) as usize;
        if len > 4_000_000 {
            return Err("paquete inválido".into());
        }
        if len == 0 {
            continue;
        }
        packet.resize(len, 0);
        stream.read_exact(&mut packet)?;
        if is_audio {
            if let Some(speaker) = &mut speaker {
                speaker.play(&packet);
            }
            continue;
        }
        if decoder.decode(&packet, &mut frame, camera.is_connected())? {
            camera.send(&frame);
        }
    }
}
