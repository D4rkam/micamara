//! Ventana nativa (Win32 + GDI) e ícono junto al reloj.
//! Solo se redibuja cuando cambia el estado: en reposo no consume CPU.
use std::sync::atomic::{AtomicI32, AtomicIsize, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use windows::core::{w, Result, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::{Shell::*, WindowsAndMessaging::*};

const TRAY_MSG: u32 = WM_APP + 1;
const WIDTH: i32 = 340;
const HEIGHT: i32 = 470;

#[derive(Clone, Copy)]
pub enum Phase {
    Waiting,
    Connected,
    Live,
}

static STATUS: Mutex<(Phase, String)> = Mutex::new((Phase::Waiting, String::new()));
static QR: OnceLock<(String, qrcode::QrCode)> = OnceLock::new();
static WINDOW: AtomicIsize = AtomicIsize::new(0);
static DPI: AtomicI32 = AtomicI32::new(96);

fn window() -> HWND {
    HWND(WINDOW.load(Relaxed) as *mut _)
}

fn px(v: i32) -> i32 {
    v * DPI.load(Relaxed) / 96
}

/// Actualiza el estado desde cualquier hilo.
pub fn set(phase: Phase, detail: &str) {
    *STATUS.lock().unwrap() = (phase, detail.to_string());
    unsafe {
        let _ = InvalidateRect(window(), None, false);
    }
}

pub fn show() {
    unsafe {
        let _ = ShowWindow(window(), SW_SHOW);
        let _ = SetForegroundWindow(window());
    }
}

fn hide() {
    unsafe {
        let _ = ShowWindow(window(), SW_HIDE);
    }
}

pub fn error(text: &str) {
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), w!("MiCamara"), MB_ICONERROR);
    }
}

pub fn info(text: &str) {
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), w!("MiCamara"), MB_ICONINFORMATION);
    }
}

/// Pregunta de sí o no.
pub fn ask(text: &str) -> bool {
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), w!("MiCamara"), MB_YESNO | MB_ICONQUESTION) == IDYES
    }
}

/// Crea la ventana, lanza `worker` en otro hilo y atiende mensajes hasta "Salir".
pub fn run(ip: String, code: qrcode::QrCode, worker: impl FnOnce() + Send + 'static) -> Result<()> {
    let _ = QR.set((ip, code));
    unsafe {
        let _ = SetProcessDPIAware();
        let screen = GetDC(None);
        DPI.store(GetDeviceCaps(screen, LOGPIXELSY), Relaxed);
        ReleaseDC(None, screen);

        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance,
            lpszClassName: w!("MiCamara"),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hIcon: LoadIconW(None, IDI_APPLICATION)?,
            ..Default::default()
        };
        RegisterClassW(&class);

        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let mut r = RECT { left: 0, top: 0, right: px(WIDTH), bottom: px(HEIGHT) };
        AdjustWindowRect(&mut r, style, false)?;
        let hwnd = CreateWindowExW(
            Default::default(), class.lpszClassName, w!("MiCamara"), style,
            CW_USEDEFAULT, CW_USEDEFAULT, r.right - r.left, r.bottom - r.top,
            None, None, instance, None,
        )?;
        WINDOW.store(hwnd.0 as isize, Relaxed);

        let mut icon = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: TRAY_MSG,
            hIcon: class.hIcon,
            ..Default::default()
        };
        for (to, from) in icon.szTip.iter_mut().zip("MiCamara".encode_utf16()) {
            *to = from;
        }
        let _ = Shell_NotifyIconW(NIM_ADD, &icon);

        show();
        std::thread::spawn(worker);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            DispatchMessageW(&msg);
        }
        let _ = Shell_NotifyIconW(NIM_DELETE, &icon);
    }
    Ok(())
}

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF(r as u32 | (g as u32) << 8 | (b as u32) << 16)
}

unsafe fn fill(dc: HDC, r: RECT, color: COLORREF) {
    let brush = CreateSolidBrush(color);
    FillRect(dc, &r, brush);
    let _ = DeleteObject(brush);
}

unsafe fn text(dc: HDC, s: &str, top: i32, height: i32, size: i32, weight: i32, color: COLORREF) {
    // Con un texto vacío, DrawTextW puede leer un puntero inválido y cerrar el programa.
    if s.is_empty() {
        return;
    }
    // 1 = juego de caracteres por defecto, 5 = ClearType.
    let font = CreateFontW(-px(size), 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, w!("Segoe UI"));
    let old = SelectObject(dc, font);
    SetTextColor(dc, color);
    let mut r = RECT { left: px(20), top: px(top), right: px(WIDTH - 20), bottom: px(top + height) };
    let mut wide: Vec<u16> = s.encode_utf16().collect();
    DrawTextW(dc, &mut wide, &mut r, DT_CENTER | DT_WORDBREAK);
    SelectObject(dc, old);
    let _ = DeleteObject(font);
}

unsafe fn paint(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let dc = BeginPaint(hwnd, &mut ps);
    let (phase, detail) = STATUS.lock().unwrap().clone();
    let white = rgb(255, 255, 255);
    let ink = rgb(28, 32, 38);
    // Luz testigo, como en una cámara: rojo solo cuando se está usando.
    let (title, color) = match phase {
        Phase::Waiting => ("Esperando el teléfono", rgb(84, 94, 110)),
        Phase::Connected => ("Teléfono conectado", rgb(24, 128, 92)),
        Phase::Live => ("Cámara en uso", rgb(196, 43, 43)),
    };
    fill(dc, RECT { left: 0, top: 0, right: px(WIDTH), bottom: px(HEIGHT) }, white);
    fill(dc, RECT { left: 0, top: 0, right: px(WIDTH), bottom: px(72) }, color);
    SetBkMode(dc, TRANSPARENT);
    text(dc, title, 21, 32, 22, 600, white);

    if let Some((ip, code)) = QR.get() {
        let n = code.width();
        let cell = px(240) / n as i32;
        let left = (px(WIDTH) - cell * n as i32) / 2;
        for (i, module) in code.to_colors().into_iter().enumerate() {
            if module == qrcode::Color::Dark {
                let x = left + (i % n) as i32 * cell;
                let y = px(96) + (i / n) as i32 * cell;
                fill(dc, RECT { left: x, top: y, right: x + cell, bottom: y + cell }, ink);
            }
        }
        text(dc, "Escaneá el código desde la app o escribí esta IP", 348, 24, 12, 400, ink);
        text(dc, ip, 370, 34, 26, 600, ink);
    }
    text(dc, &detail, 416, 46, 13, 400, rgb(84, 94, 110));
    let _ = EndPaint(hwnd, &ps);
}

unsafe fn menu(hwnd: HWND) {
    let Ok(menu) = CreatePopupMenu() else { return };
    let _ = AppendMenuW(menu, MF_STRING, 1, w!("Abrir"));
    let _ = AppendMenuW(menu, MF_STRING, 2, w!("Salir"));
    let mut p = POINT::default();
    let _ = GetCursorPos(&mut p);
    let _ = SetForegroundWindow(hwnd);
    let choice = TrackPopupMenu(menu, TPM_RETURNCMD, p.x, p.y, 0, hwnd, None);
    let _ = DestroyMenu(menu);
    match choice.0 {
        1 => show(),
        // Termina el bucle; la cámara virtual se libera al cerrar el proceso.
        2 => PostQuitMessage(0),
        _ => {}
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match (msg, lp.0 as u32) {
        (WM_PAINT, _) => paint(hwnd),
        // La X solo oculta: el programa sigue junto al reloj.
        (WM_CLOSE, _) => hide(),
        (TRAY_MSG, WM_LBUTTONUP) => show(),
        (TRAY_MSG, WM_RBUTTONUP) => menu(hwnd),
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    LRESULT(0)
}
