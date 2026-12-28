package com.socialwars.nativehost

import android.content.Context
import android.opengl.GLSurfaceView
import android.view.MotionEvent
import kotlin.math.abs

internal class SocialWarsSurface(context: Context) : GLSurfaceView(context) {
    private val gameRenderer = SocialWarsRenderer(context)

    init {
        setEGLContextClientVersion(2)
        preserveEGLContextOnPause = true
        setRenderer(gameRenderer)
        renderMode = RENDERMODE_CONTINUOUSLY
    }

    private var lastX = 0f
    private var lastY = 0f
    private var lastDistance = 0f

    override fun onTouchEvent(event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                lastX = event.x
                lastY = event.y
                return true
            }
            MotionEvent.ACTION_POINTER_DOWN -> {
                if (event.pointerCount >= 2) lastDistance = distance(event)
                return true
            }
            MotionEvent.ACTION_MOVE -> {
                if (event.pointerCount >= 2) {
                    val current = distance(event)
                    if (lastDistance > 0f && current > 0f) {
                        val ratio = current / lastDistance
                        queueEvent { gameRenderer.zoomBy(ratio) }
                    }
                    lastDistance = current
                } else {
                    val dx = event.x - lastX
                    val dy = event.y - lastY
                    queueEvent { gameRenderer.panBy(dx, dy) }
                }
                lastX = event.x
                lastY = event.y
                return true
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP, MotionEvent.ACTION_CANCEL -> {
                lastDistance = 0f
                return true
            }
        }
        return true
    }

    private fun distance(event: MotionEvent): Float {
        if (event.pointerCount < 2) return 0f
        val dx = event.getX(0) - event.getX(1)
        val dy = event.getY(0) - event.getY(1)
        return kotlin.math.sqrt(dx * dx + dy * dy)
    }
}
