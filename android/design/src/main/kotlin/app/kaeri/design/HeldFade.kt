// The alpha of a picture held over the video: full at once while it holds, then faded out as the
// new picture comes up under it.

package app.kaeri.design

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember

/**
 * The held picture's alpha, read as it draws. [up] puts it at 1 at once, in the same frame. When it
 * lets go a [crossfade] runs on [Motion.standard] at full speed, so Remove animations (animator
 * scale 0) keeps it as the crossfade it is; any other fade is a plain [fadeMs] one that follows the
 * system's scale.
 */
@Composable
fun rememberHeldFade(up: Boolean, crossfade: Boolean, fadeMs: Int): () -> Float {
    val fade = remember { Animatable(0f) }
    LaunchedEffect(up, crossfade) {
        when {
            up -> fade.snapTo(1f)
            crossfade -> atFullSpeed { fade.animateTo(0f, Motion.standard()) }
            else -> fade.animateTo(0f, tween(fadeMs))
        }
    }
    return { if (up) 1f else fade.value }
}
