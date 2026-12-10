package com.skyline.gcs.ui.controller

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.skyline.gcs.core.CoreRepository
import com.skyline.gcs.core.LinkType
import com.skyline.gcs.safety.PreflightPanel
import com.skyline.gcs.settings.Settings
import com.skyline.gcs.ui.hud.HudCanvas
import com.skyline.gcs.ui.proximity.ProximityRadar
import com.skyline.gcs.ui.sim.SimView
import com.skyline.gcs.ui.theme.LocalHud
import com.skyline.gcs.video.VideoSurface
import uniffi.skyline_core.UiMode

/**
 * The flying screen. Layers (bottom → top): video OR simulator view, HUD canvas, proximity
 * radar, virtual sticks, controls. RTL and LAND are always visible and large.
 */
@Composable
fun FlightScreen(repo: CoreRepository, settings: Settings) {
    val snap by repo.snapshot.collectAsStateWithLifecycle()
    val link by repo.link.collectAsStateWithLifecycle()
    val video by repo.video.collectAsStateWithLifecycle()
    val hud = LocalHud.current
    // Throttle stick starts at the bottom on whichever side holds it.
    val sticks = remember(settings.stickMode) {
        StickState().apply { if (settings.stickMode == com.skyline.gcs.settings.StickMode.MODE1) { ly = 0f; ry = -1f } }
    }
    var showChecklist by remember { mutableStateOf(false) }
    var confirmDisarm by remember { mutableStateOf(false) }
    val view = LocalView.current

    DisposableEffect(Unit) {
        view.keepScreenOn = true
        repo.core.setManualEnabled(true)
        onDispose { repo.core.setManualEnabled(false); view.keepScreenOn = false }
    }
    val handle = remember(link) { repo.core.sticksHandle().toLong() }
    val s = snap

    Box(Modifier.fillMaxSize()) {
        when {
            link == LinkType.SIMULATOR -> SimView(repo, Modifier.fillMaxSize())
            video != null -> VideoSurface(video!!, Modifier.fillMaxSize())
        }
        HudCanvas(s, settings.metric, transparentHorizon = link == LinkType.SIMULATOR || video != null, modifier = Modifier.fillMaxSize())
        ProximityRadar(s, Modifier.align(Alignment.TopEnd).padding(top = 56.dp, end = 100.dp).size(140.dp))
        VirtualSticks(sticks, settings, handle, Modifier.fillMaxSize().padding(top = 90.dp, bottom = 40.dp))

        // Flight modes
        Row(Modifier.align(Alignment.TopStart).padding(top = 56.dp, start = 8.dp), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            listOf(UiMode.STABILIZE to "STAB", UiMode.ALT_HOLD to "ALT", UiMode.LOITER to "LOIT", UiMode.AUTO to "AUTO").forEach { (m, l) ->
                FilterChip(selected = s?.mode == m, onClick = { repo.command { setMode(m) } }, label = { Text(l) })
            }
        }

        // Always-visible RTL / LAND (large targets, high contrast)
        Column(Modifier.align(Alignment.CenterEnd).padding(end = 8.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Button(onClick = { repo.command { rtl() } }, colors = ButtonDefaults.buttonColors(containerColor = hud.warn), modifier = Modifier.size(width = 96.dp, height = 64.dp)) {
                Text("RTL", fontSize = 20.sp, fontWeight = FontWeight.Black)
            }
            Button(onClick = { repo.command { land() } }, colors = ButtonDefaults.buttonColors(containerColor = hud.accent), modifier = Modifier.size(width = 96.dp, height = 64.dp)) {
                Text("LAND", fontSize = 20.sp, fontWeight = FontWeight.Black)
            }
        }

        // Arm / take-off / disarm
        Column(Modifier.align(Alignment.BottomCenter).padding(bottom = 48.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
            if (s?.armed != true) {
                SwipeToConfirm("Swipe to arm", hud.danger, onConfirm = { showChecklist = true })
            } else {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (s.altRelM < 1f) HoldToConfirm("Hold: take off 5 m", hud.ok, onConfirm = { repo.command { setMode(UiMode.GUIDED); takeoff(5f) } })
                    HoldToConfirm(if (s.altRelM > 1f) "Hold: EMERGENCY STOP" else "Hold: disarm", hud.danger, holdMs = if (s.altRelM > 1f) 2500 else 800,
                        onConfirm = { if (s.altRelM > 1f) confirmDisarm = true else repo.command { disarm() } })
                }
            }
        }
    }

    if (showChecklist) PreflightPanel(repo, onDismiss = { showChecklist = false }, onArm = { showChecklist = false; repo.command { arm() } })

    if (confirmDisarm) AlertDialog(
        onDismissRequest = { confirmDisarm = false },
        title = { Text("Stop motors in the air?") },
        text = { Text("The drone will fall. Use only to prevent injury. Prefer LAND or RTL.") },
        confirmButton = { TextButton(onClick = { confirmDisarm = false; repo.command { forceDisarm() } }) { Text("STOP MOTORS") } },
        dismissButton = { TextButton(onClick = { confirmDisarm = false }) { Text("Cancel") } },
    )
}
