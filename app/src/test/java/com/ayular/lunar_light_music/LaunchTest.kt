package com.ayular.lunar_light_music

import android.content.Intent
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.test.core.app.ActivityScenario
import androidx.test.core.app.ApplicationProvider
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w412dp-h915dp-420dpi")
class LaunchTest {
    @get:Rule val rule = createEmptyComposeRule()
    /** The real activity with the real player: starts, goes to the background, comes back, ends. */
    @Test fun activityLives() {
        val i = Intent(ApplicationProvider.getApplicationContext(), MainActivity::class.java).putExtra("track", "paper").putExtra("expanded", true)
        ActivityScenario.launch<MainActivity>(i).use { s ->
            rule.waitUntil(15_000) { rule.onAllNodes(hasText("再生") , true).fetchSemanticsNodes().isEmpty() }
            rule.onAllNodes(hasText("紙の月"))[2].assertIsDisplayed()
            s.moveToState(androidx.lifecycle.Lifecycle.State.CREATED); s.moveToState(androidx.lifecycle.Lifecycle.State.RESUMED)
            rule.onAllNodes(hasText("紙の月"))[2].assertIsDisplayed()
        }
    }
}
