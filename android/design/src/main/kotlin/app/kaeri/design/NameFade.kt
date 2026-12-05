// A name changing in place, on a face, a row or a rail: the new name fades in over 200 ms
// (ease-out) while the old fades out over 300 ms (ease-in), both drawn, never an empty frame.
// The same with Remove animations on: the fade runs on its own clock at full speed.

package app.kaeri.design

import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch

private class NameLayer<T>(val value: T, val alpha: Animatable<Float, androidx.compose.animation.core.AnimationVector1D>)

/**
 * Crossfades [content] when [value] changes: the new in on [Motion.fadeIn], the old out on
 * [Motion.fadeOut], at full speed whatever the animator scale. The first value shows at once.
 */
@Composable
fun <T> NameFade(
    value: T,
    modifier: Modifier = Modifier,
    contentAlignment: Alignment = Alignment.TopStart,
    content: @Composable (T) -> Unit,
) {
    val layers = remember { mutableStateListOf(NameLayer(value, Animatable(1f))) }
    LaunchedEffect(value) {
        if (layers.last().value == value) return@LaunchedEffect
        val fresh = NameLayer(value, Animatable(0f))
        val old = layers.toList()
        layers.add(fresh)
        atFullSpeed {
            coroutineScope {
                old.forEach { layer -> launch { layer.alpha.animateTo(0f, Motion.fadeOut()) } }
                launch { fresh.alpha.animateTo(1f, Motion.fadeIn()) }
            }
        }
        layers.removeAll { it !== fresh }
    }
    Box(modifier, contentAlignment = contentAlignment) {
        for (layer in layers.toList()) {
            key(layer) {
                Box(Modifier.graphicsLayer { alpha = layer.alpha.value }) { content(layer.value) }
            }
        }
    }
}
