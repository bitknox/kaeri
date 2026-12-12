// The rail: six icons in 48 × 48 pills centred at x 72 while collapsed, a 240-wide drawer with
// labels while focus is in it. Moving through it never switches screens; Center does.

package app.kaeri.tv.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight

import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.platform.LocalContext
import app.kaeri.i18n.Strings
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.tv.material3.ClickableSurfaceDefaults
import androidx.tv.material3.Icon
import androidx.tv.material3.MaterialTheme
import androidx.tv.material3.NavigationDrawerScope
import androidx.tv.material3.Surface
import androidx.tv.material3.Text
import app.kaeri.design.ObiSilk
import app.kaeri.tv.ui.Canvas
import app.kaeri.tv.ui.PrivateRailBadge
import app.kaeri.tv.ui.tryFocus

/** The rail's items' requesters, so Back and Left can open it on the current destination. */
@Stable
class RailFocus {
    val requesters: Map<Destination, FocusRequester> = Destination.entries.associateWith { FocusRequester() }

    /** Open the rail with focus on [destination]. */
    fun open(destination: Destination): Boolean = requesters.getValue(destination).tryFocus()
}

/**
 * The rail inside tv-material's modal drawer. Focus entering it from the content lands on the
 * current destination, whichever item is nearest; [onRight] takes focus back to the content.
 */
@Composable
fun NavigationDrawerScope.Rail(
    current: Destination,
    focus: RailFocus,
    onSelect: (Destination) -> Unit,
    modifier: Modifier = Modifier,
    /** The private mode badge at the rail's foot was selected: it asks whether to turn it off. */
    onPrivate: () -> Unit = {},
    /** A room is up: Watch together carries a water dot while it isn't current, the way back from anywhere. */
    inRoom: Boolean = false,
) {
    val open = hasFocus
    Column(
        modifier
            .fillMaxHeight()
            .width(if (open) Canvas.Drawer else Canvas.Rail)
            // Collapsed, a ground strip, so content scrolling under it never shows through the icons.
            .background(if (open) ObiSilk.Raised else ObiSilk.Ground)
            .focusProperties {
                onEnter = { focus.requesters.getValue(current).tryFocus() }
            }
            // A group of its own, so the redirect runs as focus enters it rather than per item.
            .focusGroup()
            .padding(start = if (open) 24.dp else Canvas.SafeX, end = if (open) 16.dp else 0.dp, top = Canvas.SafeY, bottom = Canvas.SafeY),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Destination.entries.forEach { destination ->
            if (destination == Destination.Settings) Spacer(Modifier.weight(1f))
            RailItem(
                destination = destination,
                current = destination == current,
                open = open,
                inRoom = inRoom && destination == Destination.Together,
                onClick = { onSelect(destination) },
                modifier = Modifier.focusRequester(focus.requesters.getValue(destination)),
            )
            if (destination == Destination.Search) Spacer(Modifier.height(16.dp))
        }
        // While private mode is on, its badge at the foot, under Settings.
        PrivateRailBadge(onPrivate)
    }
}

/**
 * One item: an icon in a pill, with its label while the rail is open. The current destination is
 * amber-light on the ground, or the amber container when open; focused, silk with a ground label.
 * [inRoom] puts an 8 dp water dot at the icon's top end, ringed in the item's container, and says
 * "Your room" as its state, unless the item is current.
 */
@Composable
private fun RailItem(destination: Destination, current: Boolean, open: Boolean, onClick: () -> Unit, modifier: Modifier, inRoom: Boolean = false) {
    val context = LocalContext.current
    val dot = inRoom && !current
    var focused by remember { mutableStateOf(false) }
    val idle = when {
        current && open -> ObiSilk.AmberContainer
        else -> androidx.compose.ui.graphics.Color.Transparent
    }
    val content = when {
        current -> ObiSilk.OnAmberContainer
        open -> ObiSilk.Silk
        else -> ObiSilk.Haze
    }
    Surface(
        onClick = onClick,
        modifier = modifier
            .heightIn(min = 48.dp)
            .then(if (open) Modifier.width(Canvas.Drawer - 40.dp) else Modifier.width(48.dp))
            .onFocusChanged { focused = it.isFocused }
            .semantics {
                role = Role.Tab
                selected = current
                if (dot) stateDescription = Strings.roomPlaceYours(context)
            },
        shape = ClickableSurfaceDefaults.shape(CircleShape),
        colors = ClickableSurfaceDefaults.colors(
            containerColor = idle,
            contentColor = content,
            focusedContainerColor = ObiSilk.Silk,
            focusedContentColor = ObiSilk.Ground,
            pressedContainerColor = ObiSilk.Silk,
            pressedContentColor = ObiSilk.Ground,
        ),
        scale = ClickableSurfaceDefaults.scale(focusedScale = 1f),
    ) {
        Row(Modifier.heightIn(min = 48.dp).padding(start = 12.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.size(24.dp)) {
                Icon(destination.icon, contentDescription = if (open) null else stringResource(destination.label), modifier = Modifier.size(24.dp))
                if (dot) {
                    // 8 dp at the pill's top end (9 dp in from its corner), ringed 2 dp in what's behind it.
                    val ring = when {
                        focused -> ObiSilk.Silk
                        open -> ObiSilk.Raised
                        else -> ObiSilk.Ground
                    }
                    Box(
                        Modifier.align(Alignment.TopEnd).offset(x = 5.dp, y = (-5).dp).size(12.dp)
                            .background(ring, CircleShape).padding(2.dp).background(ObiSilk.Water, CircleShape),
                    )
                }
            }
            if (open) {
                Spacer(Modifier.width(16.dp))
                Text(stringResource(destination.label), style = MaterialTheme.typography.labelLarge, maxLines = 1, modifier = Modifier.weight(1f))
                if (current && focused) {
                    Box(Modifier.padding(end = 16.dp).size(6.dp).background(ObiSilk.Amber, CircleShape))
                }
            }
        }
    }
}
