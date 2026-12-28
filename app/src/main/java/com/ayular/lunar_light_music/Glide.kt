package com.ayular.lunar_light_music

import androidx.compose.animation.core.DecayAnimation
import androidx.compose.animation.core.DecayAnimationSpec
import androidx.compose.animation.core.VectorConverter
import androidx.compose.animation.rememberSplineBasedDecay
import androidx.compose.foundation.gestures.FlingBehavior
import androidx.compose.foundation.gestures.ScrollScope
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.platform.LocalView
import kotlin.math.abs

/**
 * Android's fling, moving from the first picture after the finger has left. Compose's own stands still for that one: the list
 * stops for a moment, and as nothing was drawn, the picture after it has only half the usual time and comes late as well.
 */
class Glide(private val decay: DecayAnimationSpec<Float>, private val frame: Long) : FlingBehavior {
    override suspend fun ScrollScope.performFling(initialVelocity: Float): Float {
        if (abs(initialVelocity) <= 1f) return initialVelocity
        val way = DecayAnimation(decay, Float.VectorConverter, 0f, initialVelocity)
        var start = 0L; var last = 0f; var left = initialVelocity; var over = false
        while (!over) withFrameNanos { now ->
            if (start == 0L) start = now - frame
            val t = (now - start).coerceAtMost(way.durationNanos)
            val at = way.getValueFromNanos(t); val step = at - last; last = at
            left = way.getVelocityVectorFromNanos(t).value
            over = t >= way.durationNanos || abs(step - scrollBy(step)) > .5f
        }
        return left
    }
}

@Composable
fun rememberGlide(): FlingBehavior {
    val decay = rememberSplineBasedDecay<Float>(); val rate = LocalView.current.display?.refreshRate?.takeIf { it > 1f } ?: 60f
    return remember(decay, rate) { Glide(decay, (1e9 / rate).toLong()) }
}
