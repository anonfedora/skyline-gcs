package com.skyline.gcs.ui.controller

import android.view.HapticFeedbackConstants
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

/** Swipe-to-arm: an accidental tap can never start the motors. */
@Composable
fun SwipeToConfirm(label: String, color: Color, onConfirm: () -> Unit, modifier: Modifier = Modifier) {
    val view = LocalView.current
    val widthPx = with(LocalDensity.current) { 220.dp.toPx() }
    val knobPx = with(LocalDensity.current) { 48.dp.toPx() }
    var x by remember { mutableFloatStateOf(0f) }
    Box(
        modifier.width(220.dp).height(48.dp).clip(RoundedCornerShape(24.dp)).background(Color(0xCC000000))
            .semantics { contentDescription = label }
            .pointerInput(Unit) {
                detectHorizontalDragGestures(
                    onDragEnd = {
                        if (x > widthPx - knobPx * 1.2f) { view.performHapticFeedback(HapticFeedbackConstants.CONFIRM); onConfirm() }
                        x = 0f
                    },
                    onHorizontalDrag = { _, d -> x = (x + d).coerceIn(0f, widthPx - knobPx) },
                )
            },
        contentAlignment = Alignment.CenterStart,
    ) {
        Text(label, color = Color.White, modifier = Modifier.align(Alignment.Center))
        Box(Modifier.offset { IntOffset(x.roundToInt(), 0) }.size(48.dp).clip(RoundedCornerShape(24.dp)).background(color))
    }
}

/** Hold-to-confirm (take-off, in-air disarm, fence override): fills over `holdMs`. */
@Composable
fun HoldToConfirm(label: String, color: Color, holdMs: Int = 1200, onConfirm: () -> Unit, modifier: Modifier = Modifier) {
    val view = LocalView.current
    val progress = remember { Animatable(0f) }
    val scope = rememberCoroutineScope()
    Box(
        modifier.width(180.dp).height(48.dp).clip(RoundedCornerShape(12.dp)).background(Color(0xCC000000))
            .semantics { contentDescription = label }
            .pointerInput(Unit) {
                detectTapGestures(onPress = {
                    val job = scope.launch {
                        progress.animateTo(1f, tween(holdMs))
                        view.performHapticFeedback(HapticFeedbackConstants.CONFIRM)
                        onConfirm()
                    }
                    tryAwaitRelease()
                    job.cancel()
                    scope.launch { progress.snapTo(0f) }
                })
            },
        contentAlignment = Alignment.Center,
    ) {
        Box(Modifier.fillMaxHeight().fillMaxWidth(progress.value).align(Alignment.CenterStart).background(color))
        Text(label, color = Color.White)
    }
}
