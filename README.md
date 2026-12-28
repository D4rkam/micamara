# MiCamara

Usá tu celular Android como webcam en Windows, a través de la red Wi-Fi.

## Instalación

Descargá de [Releases](../../releases) el zip para Windows y el APK.

1. Descomprimí el zip en una carpeta fija (no la muevas después).
2. Clic derecho en `instalar.bat` y **Ejecutar como administrador**. Se hace una sola vez.
3. Instalá el APK en el teléfono.
4. Abrí `micamara.exe`. Si el firewall pregunta, permití el acceso en redes privadas.
5. Con el teléfono en la misma red, escaneá el QR desde la app.
6. Elegí la cámara virtual de softcam en Discord u otro programa.

Al conectarse, la calidad queda guardada. Si la cambiás, apagá y prendé la cámara en Discord.

**Seguridad:** cualquier equipo de tu red puede conectarse. Usala solo en redes de confianza.

## Compilar (Windows x64)

Necesitás Rust y las Build Tools de Visual Studio con la carga de trabajo de C++.

```powershell
powershell -ExecutionPolicy Bypass -File .\preparar.ps1
```

El resultado queda en `dist`. El código de la app Android está en `android`.

## Créditos

Usa [softcam](https://github.com/tshino/softcam), de tshino (licencia MIT, incluida en la release).
