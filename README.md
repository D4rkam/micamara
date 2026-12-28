# MiCamara

Usá tu celular Android como webcam en Windows, a través de la red Wi-Fi.

## Instalación

Descargá de [Releases](../../releases) `micamara.exe` (PC) y `micamara.apk` (teléfono).

1. Instalá el APK en el teléfono. Si ya tenías una versión anterior, desinstalala antes.
2. Abrí `micamara.exe`. La primera vez pide permiso de administrador para registrar la cámara virtual.
3. Si el firewall pregunta, permití el acceso en redes privadas.
4. Con el teléfono en la misma red, escaneá el QR desde la app.
5. Elegí la cámara virtual de softcam en Discord u otro programa.

Si Windows SmartScreen muestra una advertencia, es porque el ejecutable no está firmado.

## Micrófono (opcional)

1. Al abrir `micamara.exe`, aceptá instalar el micrófono y tocá **Install Driver**.
2. Reiniciá la PC.
3. En la app del teléfono, activá **Micrófono**.
4. En Discord, elegí **CABLE Output** como micrófono.

El micrófono usa [VB-CABLE](https://www.vb-cable.com), de VB-Audio, incluido sin modificar. Es donationware: si te sirve, podés apoyar a sus autores en su sitio.

Si dijiste que no y cambiaste de idea, borrá el archivo `%LOCALAPPDATA%\MiCamara\sin-microfono`.

## Uso

- La franja de la ventana indica el estado: gris (esperando), verde (teléfono conectado) o roja (cámara en uso).
- La X oculta la ventana junto al reloj. Para salir, clic derecho en el ícono y **Salir**.
- La calidad queda guardada en `calidad.txt`, junto al ejecutable. Si cambia, apagá y prendé la cámara en Discord.

**Seguridad:** cualquier equipo de tu red puede conectarse. Usala solo en redes de confianza.

## Desinstalar

Cerrá MiCamara y los programas que usen la cámara. En una PowerShell como administrador:

```powershell
regsvr32 /u "$env:LOCALAPPDATA\MiCamara\softcam.dll"
```

Después borrá la carpeta `%LOCALAPPDATA%\MiCamara` y el ejecutable.

## Compilar (Windows x64)

Necesitás Rust y las Build Tools de Visual Studio con la carga de trabajo de C++.

```powershell
powershell -ExecutionPolicy Bypass -File .\preparar.ps1
```

El resultado queda en `dist`. El código de la app Android está en `android`.

Al publicar una release, GitHub Actions compila el `.exe` (con la DLL incluida) y el APK, y los adjunta.

## Créditos

Usa [softcam](https://github.com/tshino/softcam), de tshino (licencia MIT, incluida en cada release).
