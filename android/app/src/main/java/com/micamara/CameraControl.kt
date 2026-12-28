package com.micamara

import android.annotation.SuppressLint
import android.content.Context
import android.hardware.camera2.*
import android.os.Handler
import android.util.Range
import android.util.Size
import android.view.Surface
import android.media.MediaCodec

/** Maneja la cámara. Todo se ejecuta en el hilo de `handler`. */
class CameraControl(
    context: Context, private val size: Size, private val fps: Int,
    private val encoder: Surface, private val preview: Surface, private val handler: Handler,
    private var front: Boolean, private val fail: (String) -> Unit
) {
    private val manager = context.getSystemService(CameraManager::class.java)
    private var device: CameraDevice? = null
    private var session: CameraCaptureSession? = null
    private var fpsRange = Range(30, 30)
    private var active = true
    private var eco = false
    private var closed = false

    fun start() { handler.post { open() } }
    fun switchTo(useFront: Boolean) { handler.post { if (front != useFront) { front = useFront; release(); open() } } }
    fun setActive(value: Boolean) { handler.post { active = value; update() } }
    fun setEco(value: Boolean) { handler.post { eco = value; update() } }
    fun close() { handler.post { closed = true; release() } }

    private fun release() { device?.close(); device = null; session = null }

    @SuppressLint("MissingPermission")
    private fun open() {
        if (closed) return
        try {
            val facing = if (front) CameraCharacteristics.LENS_FACING_FRONT else CameraCharacteristics.LENS_FACING_BACK
            val id = manager.cameraIdList.first {
                manager.getCameraCharacteristics(it).get(CameraCharacteristics.LENS_FACING) == facing
            }
            val traits = manager.getCameraCharacteristics(id)
            val sizes = traits.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP)!!
                .getOutputSizes(MediaCodec::class.java)
            check(size in sizes) { "esta cámara no admite ${size.height}p" }
            val ranges = traits.get(CameraCharacteristics.CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES)!!
            fpsRange = ranges.filter { it.upper == fps }.maxByOrNull { it.lower }
                ?: ranges.filter { it.upper == 30 }.maxByOrNull { it.lower } ?: Range(30, 30)
            manager.openCamera(id, object : CameraDevice.StateCallback() {
                override fun onOpened(d: CameraDevice) {
                    if (closed) { d.close(); return }
                    device = d
                    @Suppress("DEPRECATION")
                    d.createCaptureSession(listOf(encoder, preview), object : CameraCaptureSession.StateCallback() {
                        override fun onConfigured(s: CameraCaptureSession) {
                            if (d === device) { session = s; update() }
                        }
                        override fun onConfigureFailed(s: CameraCaptureSession) = fail("no pude iniciar la cámara")
                    }, handler)
                }
                override fun onDisconnected(d: CameraDevice) = fail("cámara desconectada")
                override fun onError(d: CameraDevice, error: Int) = fail("error de cámara $error")
            }, handler)
        } catch (e: Exception) {
            fail(e.message ?: "error de cámara")
        }
    }

    private fun update() {
        val s = session ?: return
        runCatching {
            if (!active) s.stopRepeating()
            else s.setRepeatingRequest(s.device.createCaptureRequest(CameraDevice.TEMPLATE_RECORD).apply {
                addTarget(encoder)
                if (!eco) addTarget(preview)
                set(CaptureRequest.CONTROL_AE_TARGET_FPS_RANGE, fpsRange)
            }.build(), null, handler)
        }
    }
}
