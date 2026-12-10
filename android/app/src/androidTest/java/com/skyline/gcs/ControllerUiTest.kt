package com.skyline.gcs

import androidx.compose.foundation.layout.Box
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeRight
import androidx.compose.ui.test.swipeUp
import androidx.test.ext.junit.runners.AndroidJUnit4
import com.skyline.gcs.settings.Settings
import com.skyline.gcs.ui.controller.StickState
import com.skyline.gcs.ui.controller.SwipeToConfirm
import com.skyline.gcs.ui.controller.VirtualSticks
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class ControllerUiTest {
    @get:Rule val rule = createComposeRule()

    @Test fun swipeToArmRequiresFullSwipe() {
        var armed = false
        rule.setContent { SwipeToConfirm("Swipe to arm", Color.Red, onConfirm = { armed = true }) }
        rule.onNodeWithContentDescription("Swipe to arm").performTouchInput { swipeRight(startX = left + 5f, endX = centerX) }
        assertFalse(armed)
        rule.onNodeWithContentDescription("Swipe to arm").performTouchInput { swipeRight(startX = left + 5f, endX = right) }
        rule.waitForIdle()
        assertTrue(armed)
    }

    @Test fun rightStickSpringsBackThrottleHolds() {
        val st = StickState()
        // handle = 0: no JNI calls in the test (sampler only runs with a live connection)
        rule.setContent { Box { VirtualSticks(st, Settings(), handle = 0L) } }
        rule.onNodeWithContentDescription("left stick").performTouchInput { swipeUp(startY = bottom - 5f, endY = centerY) }
        rule.waitForIdle()
        assertTrue("throttle stays where released", st.ly > -0.5f)
        rule.onNodeWithContentDescription("right stick").performTouchInput { swipeRight(startX = centerX, endX = right) }
        rule.waitForIdle()
        assertEquals(0f, st.rx, 1e-3f)
        assertEquals(0f, st.ry, 1e-3f)
    }
}
