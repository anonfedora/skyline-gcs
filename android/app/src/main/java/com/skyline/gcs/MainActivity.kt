package com.skyline.gcs

import android.os.Bundle
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.getValue
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.skyline.gcs.input.GamepadInput
import com.skyline.gcs.settings.Settings
import com.skyline.gcs.ui.AppNav
import com.skyline.gcs.ui.theme.SkylineTheme

class MainActivity : ComponentActivity() {
    private val gamepad: GamepadInput get() = SkylineApp.instance.gamepad

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        // Keep the screen on for the whole session; flight screens also set keepScreenOn.
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        WindowCompat.getInsetsController(window, window.decorView).apply {
            hide(WindowInsetsCompat.Type.systemBars())
            systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        }
        val app = SkylineApp.instance
        setContent {
            val settings by app.settings.flow.collectAsStateWithLifecycle(initialValue = Settings())
            SkylineTheme(sunlight = settings.sunlightMode) {
                AppNav(app, settings)
            }
        }
    }

    // Physical gamepads (Bluetooth / USB-C): route joystick events to the gamepad mapper.
    override fun dispatchGenericMotionEvent(ev: MotionEvent): Boolean {
        if (ev.isFromSource(InputDevice.SOURCE_JOYSTICK) && ev.action == MotionEvent.ACTION_MOVE) {
            gamepad.onMotion(ev); return true
        }
        return super.dispatchGenericMotionEvent(ev)
    }

    override fun dispatchKeyEvent(ev: KeyEvent): Boolean {
        if (ev.isFromSource(InputDevice.SOURCE_GAMEPAD) && gamepad.onKey(ev)) return true
        return super.dispatchKeyEvent(ev)
    }
}
