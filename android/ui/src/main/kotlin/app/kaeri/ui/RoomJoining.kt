// A Join or Rejoin while the join it asked for is under way: a small spinner and "Joining…" in
// the same button, with its colours and width kept, until the room answers.

package app.kaeri.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.size
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.dp
import app.kaeri.i18n.Strings

/**
 * [label], or the spinner and "Joining…" while [joining]. Both are always laid out, the one not
 * shown kept invisible and silent, so the button is as wide as the wider of them throughout and
 * doesn't change size when the join starts or ends.
 */
@Composable
fun JoiningLabel(label: String, joining: Boolean, style: TextStyle = LocalTextStyle.current) {
    val busy = Strings.roomJoining(LocalContext.current)
    Box(contentAlignment = Alignment.Center) {
        Text(label, style = style, maxLines = 1, modifier = if (joining) Modifier.alpha(0f).clearAndSetSemantics {} else Modifier)
        Row(
            modifier = if (joining) Modifier else Modifier.alpha(0f).clearAndSetSemantics {},
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            // The spinner runs only while it shows; hidden, a spacer holds its place.
            if (joining) CircularProgressIndicator(Modifier.size(14.dp), color = LocalContentColor.current, strokeWidth = 2.dp) else Spacer(Modifier.size(14.dp))
            Text(busy, style = style, maxLines = 1)
        }
    }
}
