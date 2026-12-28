package com.micamara

import android.content.Context
import android.view.View
import android.view.ViewGroup

/** Vista previa 16:9 y panel: lado a lado si hay ancho, apilados si no. */
class ResponsiveLayout(context: Context, private val preview: View, private val panel: View) :
    ViewGroup(context) {

    private val density = resources.displayMetrics.density
    private val gap = (16 * density).toInt()

    init {
        addView(preview)
        addView(panel)
    }

    private fun exact(size: Int) = MeasureSpec.makeMeasureSpec(size, MeasureSpec.EXACTLY)

    private fun wide(w: Int, h: Int) = w > h

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        val totalW = MeasureSpec.getSize(widthSpec)
        val totalH = MeasureSpec.getSize(heightSpec)
        val w = maxOf(totalW - paddingLeft - paddingRight, 0)
        val h = maxOf(totalH - paddingTop - paddingBottom, 0)
        val side = wide(w, h)
        // Ancho del panel: 40 %, entre 220 y 420 dp, sin pasar de la mitad.
        val panelW = if (side)
            minOf((w * 0.4f).toInt().coerceIn((220 * density).toInt(), (420 * density).toInt()), w / 2)
        else w
        val maxW = if (side) maxOf(w - panelW - gap, 0) else w
        val maxH = if (side) h else h / 2
        val previewW = minOf(maxW, maxH * 16 / 9)
        val previewH = previewW * 9 / 16
        preview.measure(exact(previewW), exact(previewH))
        val panelH = if (side) h else maxOf(h - previewH - gap, 0)
        panel.measure(exact(panelW), exact(panelH))
        setMeasuredDimension(totalW, totalH)
    }

    override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) {
        val w = r - l - paddingLeft - paddingRight
        val h = b - t - paddingTop - paddingBottom
        val pw = preview.measuredWidth
        val ph = preview.measuredHeight
        val side = wide(w, h)
        val x = if (side) paddingLeft else paddingLeft + (w - pw) / 2
        val y = if (side) paddingTop + (h - ph) / 2 else paddingTop
        preview.layout(x, y, x + pw, y + ph)
        val px = if (side) r - l - paddingRight - panel.measuredWidth else paddingLeft
        val py = if (side) paddingTop else y + ph + gap
        panel.layout(px, py, px + panel.measuredWidth, py + panel.measuredHeight)
    }
}
