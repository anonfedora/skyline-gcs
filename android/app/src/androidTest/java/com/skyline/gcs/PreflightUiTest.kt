package com.skyline.gcs

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.test.ext.junit.runners.AndroidJUnit4
import com.skyline.gcs.safety.ChecklistDialog
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import uniffi.skyline_core.Check

@RunWith(AndroidJUnit4::class)
class PreflightUiTest {
    @get:Rule val rule = createComposeRule()

    private fun check(id: String, level: Int) = Check(id, id, level.toUByte(), "")

    @Test fun armDisabledWhileAnyItemBlocks() {
        rule.setContent { ChecklistDialog(listOf(check("gps", 0), check("param:FS_GCS_ENABLE", 2)), {}, {}, Color.Green, Color.Yellow, Color.Red) }
        rule.onNodeWithTag("arm_button").assertIsNotEnabled()
    }

    @Test fun armEnabledWithOnlyWarnings() {
        rule.setContent { ChecklistDialog(listOf(check("gps", 0), check("permit", 1)), {}, {}, Color.Green, Color.Yellow, Color.Red) }
        rule.onNodeWithTag("arm_button").assertIsEnabled()
    }
}
