package com.micamara

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.content.pm.PackageManager
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.hardware.camera2.*
import android.media.*
import android.os.*
import android.os.Process
import android.util.Size
import android.view.View
import android.view.ViewGroup
import com.google.mlkit.vision.codescanner.GmsBarcodeScanning
import android.view.SurfaceView
import android.view.WindowManager
import android.widget.*
import java.io.DataOutputStream
import java.net.InetSocketAddress
import java.net.Socket
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicLong
import kotlin.concurrent.thread

class MainActivity : Activity() {
    @Volatile private var running = false
    private var worker: Thread? = null
    private lateinit var button: Button
    private lateinit var preview: SurfaceView
    private lateinit var status: TextView

    @Volatile private var camera: CameraControl? = null
    @Volatile private var front = true
    @Volatile private var mic = false
    private var height = 720
    private var targetFps = 30
    private lateinit var speed: TextView
    private lateinit var fps: TextView
    private lateinit var lost: TextView
    private lateinit var cpu: TextView

    private fun dp(v: Int) = (v * resources.displayMetrics.density).toInt()

    private fun rounded(color: String) = GradientDrawable().apply {
        setColor(Color.parseColor(color)); cornerRadius = dp(12).toFloat()
    }

    private fun label(value: String, size: Float, color: String) = TextView(this).apply {
        text = value; textSize = size; setTextColor(Color.parseColor(color))
    }

    private fun stat(parent: LinearLayout, title: String): TextView {
        val value = label("—", 16f, "#FFFFFF")
        val row = LinearLayout(this).apply {
            background = rounded("#1E1F22")
            setPadding(dp(12), dp(8), dp(12), dp(8))
            addView(label(title, 13f, "#949BA4"), LinearLayout.LayoutParams(0, -2, 1f))
            addView(value)
        }
        parent.addView(row, LinearLayout.LayoutParams(-1, -2).apply { topMargin = dp(6) })
        return value
    }

    override fun onCreate(state: Bundle?) {
        setTheme(android.R.style.Theme_Material_NoActionBar)
        super.onCreate(state)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        val prefs = getPreferences(MODE_PRIVATE)
        val ip = EditText(this).apply {
            hint = "IP de la PC"; setText(prefs.getString("ip", "")); setSingleLine()
        }
        fun picker(values: List<String>, key: String) = Spinner(this).apply {
            adapter = ArrayAdapter(this@MainActivity, android.R.layout.simple_spinner_dropdown_item, values)
            setSelection(prefs.getInt(key, if (key == "quality") 1 else 0))
        }
        val quality = picker(listOf("360p", "720p", "1080p"), "quality")
        val rate = picker(listOf("30 fps", "60 fps"), "rate")
        button = Button(this).apply {
            text = "Transmitir"; background = rounded("#5865F2"); setTextColor(Color.WHITE)
        }
        button.setOnClickListener {
            if (running) running = false
            else if (checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED)
                requestPermissions(arrayOf(Manifest.permission.CAMERA), 1)
            else if (worker?.isAlive != true) {
                val host = ip.text.toString().trim()
                prefs.edit().putString("ip", host)
                    .putInt("quality", quality.selectedItemPosition)
                    .putInt("rate", rate.selectedItemPosition).apply()
                height = intArrayOf(360, 720, 1080)[quality.selectedItemPosition]
                targetFps = if (rate.selectedItemPosition == 1) 60 else 30
                running = true
                button.text = "Detener"
                status.text = "Conectando…"
                worker = thread { stream(host) }
            }
        }
        mic = prefs.getBoolean("mic", false)
        val micSwitch = Switch(this).apply {
            text = "Micrófono"; setTextColor(Color.WHITE); isChecked = mic
        }
        micSwitch.setOnCheckedChangeListener { _, on ->
            mic = on
            prefs.edit().putBoolean("mic", on).apply()
            if (on && checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED)
                requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO), 2)
        }
        preview = SurfaceView(this).apply { holder.setFixedSize(640, 360) }
        front = prefs.getBoolean("front", true)
        val flip = Button(this).apply { text = "Cambiar cámara" }
        flip.setOnClickListener {
            front = !front
            prefs.edit().putBoolean("front", front).apply()
            camera?.switchTo(front)
            Toast.makeText(this, if (front) "Cámara frontal" else "Cámara trasera", Toast.LENGTH_SHORT).show()
        }
        val eco = Button(this).apply { text = "Modo ahorro" }
        eco.setOnClickListener { setEco(true) }
        val scan = Button(this).apply { text = "Escanear QR" }
        scan.setOnClickListener {
            GmsBarcodeScanning.getClient(this).startScan()
                .addOnSuccessListener { code ->
                    val value = code.rawValue ?: ""
                    if (value.startsWith("micamara://")) {
                        ip.setText(value.removePrefix("micamara://"))
                        if (!running) button.performClick()
                    } else Toast.makeText(this, "Ese QR no es de MiCamara", Toast.LENGTH_LONG).show()
                }
                .addOnFailureListener { Toast.makeText(this, "No pude escanear: ${it.message}", Toast.LENGTH_LONG).show() }
        }
        status = label("Sin transmitir", 14f, "#B5BAC1").apply { setPadding(0, dp(8), 0, 0) }

        val panel = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            addView(label("MiCamara", 22f, "#FFFFFF"))
            addView(ip)
            addView(LinearLayout(this@MainActivity).apply {
                addView(quality, LinearLayout.LayoutParams(0, dp(48), 1f))
                addView(rate, LinearLayout.LayoutParams(0, dp(48), 1f))
            })
            addView(button, LinearLayout.LayoutParams(-1, dp(48)))
            addView(micSwitch); addView(scan); addView(flip); addView(eco)
            addView(status)
        }
        speed = stat(panel, "Envío")
        fps = stat(panel, "Cuadros por segundo")
        lost = stat(panel, "Cuadros descartados")
        cpu = stat(panel, "CPU de la app")

        val scroll = ScrollView(this).apply { addView(panel) }
        setContentView(ResponsiveLayout(this, preview, scroll).apply {
            setBackgroundColor(Color.parseColor("#111214"))
            setPadding(dp(16), dp(16), dp(16), dp(16))
        })
    }

    private var cover: View? = null

    /** Pantalla negra con brillo mínimo; un toque la quita. */
    private fun setEco(on: Boolean) {
        if (on == (cover != null)) return
        window.attributes = window.attributes.apply { screenBrightness = if (on) 0.01f else -1f }
        if (on) cover = View(this).apply {
            setBackgroundColor(Color.BLACK)
            setOnClickListener { setEco(false) }
            this@MainActivity.addContentView(this, ViewGroup.LayoutParams(-1, -1))
        } else {
            (cover?.parent as? ViewGroup)?.removeView(cover)
            cover = null
        }
        camera?.setEco(on)
    }

    override fun onStop() { super.onStop(); running = false }

    /** Manda audio en bloques de 20 ms mientras el micrófono esté activado. */
    @SuppressLint("MissingPermission")
    private fun record(out: DataOutputStream) {
        val chunk = ByteArray(1920)
        var input: AudioRecord? = null
        try {
            while (running) {
                if (!mic || checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
                    // Se libera para que Android apague el indicador de micrófono.
                    input?.release(); input = null
                    Thread.sleep(100)
                    continue
                }
                val source = input ?: AudioRecord(
                    MediaRecorder.AudioSource.VOICE_COMMUNICATION, 48000,
                    AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT,
                    maxOf(AudioRecord.getMinBufferSize(48000, AudioFormat.CHANNEL_IN_MONO,
                        AudioFormat.ENCODING_PCM_16BIT), chunk.size * 2)
                ).also { input = it; it.startRecording() }
                val n = source.read(chunk, 0, chunk.size)
                check(n > 0) { "no pude leer el micrófono" }
                synchronized(out) {
                    out.writeInt(n or Int.MIN_VALUE)
                    out.write(chunk, 0, n)
                }
            }
        } catch (e: Exception) {
            if (running) runOnUiThread { Toast.makeText(this, "Micrófono: ${e.message}", Toast.LENGTH_LONG).show() }
        } finally {
            input?.release()
        }
    }

    @SuppressLint("MissingPermission")
    private fun stream(host: String) {
        val handler = Handler(HandlerThread("camara").apply { start() }.looper)
        var codec: MediaCodec? = null
        try {
            Socket().use { socket ->
                socket.connect(InetSocketAddress(host, 5000), 4000)
                socket.tcpNoDelay = true
                val out = DataOutputStream(socket.getOutputStream())
                val width = height * 16 / 9
                val base = when (height) { 360 -> 1_500_000; 720 -> 4_000_000; else -> 8_000_000 }
                out.writeBytes("MCv2")
                out.writeShort(width)
                out.writeShort(height)
                val format = MediaFormat.createVideoFormat("video/avc", width, height).apply {
                    setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface)
                    setInteger(MediaFormat.KEY_BIT_RATE, if (targetFps == 60) base * 3 / 2 else base)
                    setInteger(MediaFormat.KEY_FRAME_RATE, targetFps)
                    setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 1)
                }
                val enc = MediaCodec.createEncoderByType("video/avc").also { codec = it }
                enc.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
                val surface = enc.createInputSurface()
                enc.start()

                val control = CameraControl(this, Size(width, height), targetFps, surface,
                    preview.holder.surface, handler, front) { message ->
                    running = false
                    runOnUiThread { Toast.makeText(this, message, Toast.LENGTH_LONG).show() }
                }
                camera = control
                if (cover != null) control.setEco(true)
                control.start()
                runOnUiThread { status.text = "● Transmitiendo" }

                // La PC avisa con 1 byte si alguna app está usando la cámara.
                thread {
                    runCatching {
                        val input = socket.getInputStream()
                        while (running) {
                            val value = input.read()
                            if (value < 0) break
                            control.setActive(value == 1)
                            if (value == 1) enc.setParameters(Bundle().apply {
                                putInt(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME, 0)
                            })
                            runOnUiThread { status.text = if (value == 1) "● Transmitiendo" else "En pausa: nadie usa la cámara" }
                        }
                    }
                }

                // Si la red no da abasto, se descartan cuadros en vez de acumular retraso.
                val queue = LinkedBlockingQueue<ByteArray>(15)
                val sent = AtomicLong()
                val sender = thread {
                    try {
                        while (running) {
                            // Sin cuadros (en pausa) se envía un paquete vacío para seguir conectados.
                            val data = queue.poll(500, TimeUnit.MILLISECONDS) ?: ByteArray(0)
                            // El audio usa la misma conexión desde otro hilo.
                            synchronized(out) {
                                out.writeInt(data.size)
                                out.write(data)
                            }
                            sent.addAndGet(data.size + 4L)
                        }
                    } catch (e: Exception) {
                        if (running) runOnUiThread { Toast.makeText(this, "Se cortó la conexión", Toast.LENGTH_LONG).show() }
                        running = false
                    }
                }
                val recorder = thread { record(out) }
                var dropped = 0
                var frames = 0
                var waitKey = false
                var lastTime = SystemClock.elapsedRealtime()
                var lastCpu = Process.getElapsedCpuTime()
                val cores = Runtime.getRuntime().availableProcessors()
                val info = MediaCodec.BufferInfo()
                while (running) {
                    val now = SystemClock.elapsedRealtime()
                    if (now - lastTime >= 1000) {
                        val secs = (now - lastTime) / 1000.0
                        val used = Process.getElapsedCpuTime()
                        val mbps = sent.getAndSet(0) * 8 / 1e6 / secs
                        val rate = frames / secs
                        val load = (used - lastCpu) / (secs * 1000 * cores) * 100
                        val total = dropped
                        runOnUiThread {
                            speed.text = "%.1f Mbps".format(mbps)
                            fps.text = "%.0f".format(rate)
                            lost.text = total.toString()
                            cpu.text = "%.1f %%".format(load)
                        }
                        frames = 0; lastTime = now; lastCpu = used
                    }
                    val i = enc.dequeueOutputBuffer(info, 100_000)
                    if (i < 0) continue
                    val bytes = ByteArray(info.size)
                    enc.getOutputBuffer(i)!!.apply { position(info.offset) }.get(bytes)
                    val config = info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG != 0
                    val key = info.flags and MediaCodec.BUFFER_FLAG_KEY_FRAME != 0
                    enc.releaseOutputBuffer(i, false)
                    if (!config) frames++
                    if (waitKey && !key && !config) dropped++
                    else if (queue.offer(bytes)) { if (key) waitKey = false }
                    else {
                        dropped++
                        waitKey = true
                        enc.setParameters(Bundle().apply { putInt(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME, 0) })
                    }
                }
                socket.close()
                sender.join(500)
                recorder.join(500)
            }
        } catch (e: Exception) {
            runOnUiThread { Toast.makeText(this, "Error: ${e.message}", Toast.LENGTH_LONG).show() }
        } finally {
            running = false
            camera?.close()
            camera = null
            codec?.release()
            handler.looper.quitSafely()
            runOnUiThread { button.text = "Transmitir"; status.text = "Sin transmitir" }
        }
    }
}