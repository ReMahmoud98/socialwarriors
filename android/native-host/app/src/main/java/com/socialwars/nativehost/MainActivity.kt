package com.socialwars.nativehost

import android.app.Activity
import android.os.Bundle
import android.view.Gravity
import android.view.View
import android.widget.FrameLayout
import android.widget.TextView

class MainActivity : Activity() {
    private lateinit var surface: SocialWarsSurface

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.decorView.systemUiVisibility = (
            View.SYSTEM_UI_FLAG_FULLSCREEN
                or View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                or View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                or View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                or View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
                or View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
            )

        surface = SocialWarsSurface(this)
        val root = FrameLayout(this).apply { addView(surface) }
        val status = TextView(this).apply {
            text = "SOCIAL WARS  •  NATIVE RENDERER  •  ENGINE ${NativeBridge.protocolVersion()}"
            setTextColor(0xFFE8F0F7.toInt())
            textSize = 12f
            setPadding(18, 12, 18, 12)
            setBackgroundColor(0x990B1724.toInt())
        }
        root.addView(status, FrameLayout.LayoutParams(
            FrameLayout.LayoutParams.WRAP_CONTENT,
            FrameLayout.LayoutParams.WRAP_CONTENT,
            Gravity.TOP or Gravity.START
        ))
        setContentView(root)
    }

    override fun onResume() { super.onResume(); surface.onResume() }
    override fun onPause() { surface.onPause(); super.onPause() }
}
