package com.skyline.gcs.input

import android.content.Context
import android.os.SystemClock
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import com.skyline.gcs.core.CoreRepository
import com.skyline.gcs.core.NativeBridge
import com.skyline.gcs.ui.controller.StickShaping
import org.json.JSONObject
import uniffi.skyline_core.UiMode

/** One physical axis → one control channel, with its own deadzone, expo and inversion. */
data class AxisMap(val axis: Int, val invert: Boolean = false, val deadzone: Float = 0.06f, val expo: Float = 0.25f)

enum class Channel { ROLL, PITCH, THROTTLE, YAW }
enum class ButtonAction { ARM, DISARM, RTL, LAND, LOITER, ALT_HOLD, STABILIZE, AUTO }

data class GamepadProfile(
    val axes: Map<Channel, AxisMap> = mapOf(
        Channel.YAW to AxisMap(MotionEvent.AXIS_X),
        Channel.THROTTLE to AxisMap(MotionEvent.AXIS_Y, invert = true),
        Channel.ROLL to AxisMap(MotionEvent.AXIS_Z),
        Channel.PITCH to AxisMap(MotionEvent.AXIS_RZ, invert = true),
    ),
    val buttons: Map<Int, ButtonAction> = mapOf(
        KeyEvent.KEYCODE_BUTTON_Y to ButtonAction.RTL,
        KeyEvent.KEYCODE_BUTTON_A to ButtonAction.LAND,
        KeyEvent.KEYCODE_BUTTON_X to ButtonAction.LOITER,
        KeyEvent.KEYCODE_BUTTON_B to ButtonAction.ALT_HOLD,
    ),
    /** Throttle on a self-centring gamepad stick acts as climb-rate (centre = hold). */
    val throttleCentred: Boolean = true,
) {
    fun toJson(): String = JSONObject().apply {
        put("axes", JSONObject().apply { axes.forEach { (c, a) -> put(c.name, JSONObject().put("axis", a.axis).put("invert", a.invert).put("dz", a.deadzone.toDouble()).put("expo", a.expo.toDouble())) } })
        put("buttons", JSONObject().apply { buttons.forEach { (k, v) -> put(k.toString(), v.name) } })
        put("centred", throttleCentred)
    }.toString()

    companion object {
        fun fromJson(s: String): GamepadProfile = runCatching {
            val o = JSONObject(s)
            val ax = o.getJSONObject("axes")
            val bt = o.getJSONObject("buttons")
            GamepadProfile(
                axes = Channel.entries.filter { ax.has(it.name) }.associateWith {
                    val a = ax.getJSONObject(it.name)
                    AxisMap(a.getInt("axis"), a.getBoolean("invert"), a.getDouble("dz").toFloat(), a.getDouble("expo").toFloat())
                },
                buttons = bt.keys().asSequence().associate { it.toInt() to ButtonAction.valueOf(bt.getString(it)) },
                throttleCentred = o.optBoolean("centred", true),
            )
        }.getOrDefault(GamepadProfile())
    }
}

/**
 * Android InputDevice gamepads over Bluetooth or USB-C. Writes the same lock-free stick slot as
 * the on-screen sticks (latest value wins; Rust handles 50 Hz / 10 Hz scheduling).
 */
class GamepadInput(private val repo: CoreRepository) {
    @Volatile var profile = GamepadProfile()
    @Volatile var lastAxes: FloatArray = FloatArray(64)
        private set

    fun load(ctx: Context) {
        ctx.getSharedPreferences("gamepad", Context.MODE_PRIVATE).getString("profile", null)?.let { profile = GamepadProfile.fromJson(it) }
    }

    fun save(ctx: Context, p: GamepadProfile) {
        profile = p
        ctx.getSharedPreferences("gamepad", Context.MODE_PRIVATE).edit().putString("profile", p.toJson()).apply()
    }

    private fun read(ev: MotionEvent, m: AxisMap?): Float {
        if (m == null) return 0f
        val range = ev.device?.getMotionRange(m.axis, ev.source)
        var v = ev.getAxisValue(m.axis)
        val flat = range?.flat ?: 0f
        if (kotlin.math.abs(v) < flat) v = 0f
        if (m.invert) v = -v
        return StickShaping.expo(StickShaping.deadzone(v, m.deadzone), m.expo)
    }

    fun onMotion(ev: MotionEvent) {
        for (a in 0 until 48) lastAxes[a] = ev.getAxisValue(a) // for the mapping screen's live view
        val p = profile
        val roll = read(ev, p.axes[Channel.ROLL])
        val pitch = read(ev, p.axes[Channel.PITCH])
        val yaw = read(ev, p.axes[Channel.YAW])
        val t = read(ev, p.axes[Channel.THROTTLE])
        val throttle = if (p.throttleCentred) (t + 1f) / 2f else t.coerceIn(0f, 1f)
        val h = repo.core.sticksHandle().toLong()
        if (h != 0L) NativeBridge.setSticks(h, (pitch * 1000).toInt().toShort(), (roll * 1000).toInt().toShort(), (throttle * 1000).toInt().toShort(), (yaw * 1000).toInt().toShort(), SystemClock.uptimeMillis())
    }

    fun onKey(ev: KeyEvent): Boolean {
        if (ev.action != KeyEvent.ACTION_DOWN || ev.repeatCount > 0) return false
        val action = profile.buttons[ev.keyCode] ?: return false
        repo.command {
            when (action) {
                ButtonAction.RTL -> rtl()
                ButtonAction.LAND -> land()
                ButtonAction.LOITER -> setMode(UiMode.LOITER)
                ButtonAction.ALT_HOLD -> setMode(UiMode.ALT_HOLD)
                ButtonAction.STABILIZE -> setMode(UiMode.STABILIZE)
                ButtonAction.AUTO -> setMode(UiMode.AUTO)
                ButtonAction.ARM -> Unit   // arming stays on-screen (checklist + swipe); never a single button
                ButtonAction.DISARM -> disarm()
            }
        }
        return true
    }

    companion object {
        fun connectedGamepads(): List<InputDevice> = InputDevice.getDeviceIds().toList()
            .mapNotNull { InputDevice.getDevice(it) }
            .filter { it.sources and InputDevice.SOURCE_GAMEPAD == InputDevice.SOURCE_GAMEPAD || it.sources and InputDevice.SOURCE_JOYSTICK == InputDevice.SOURCE_JOYSTICK }
    }
}
