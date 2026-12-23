package app.opencut.android.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.window.DialogProperties
import app.opencut.android.R
import kotlinx.coroutines.delay

/** Asks before something that cannot be taken back. With [other], a second way out stands in place of Cancel. */
@Composable
fun ConfirmDialog(
    title: String,
    text: String,
    confirm: String,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
    destructive: Boolean = false,
    other: Pair<String, () -> Unit>? = null,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title, style = MaterialTheme.typography.titleLarge) },
        text = { Text(text) },
        confirmButton = {
            TextButton(onClick = { onDismiss(); onConfirm() }) {
                Text(confirm, color = if (destructive) Palette.Destructive else Palette.Primary)
            }
        },
        dismissButton = {
            if (other == null) CancelButton(onDismiss)
            else TextButton({ onDismiss(); other.second() }) { Text(other.first, color = Palette.Destructive) }
        },
    )
}

/**
 * Asks for a line of text, such as a new name. Blank can only be confirmed
 * when [blank] says what it then becomes.
 */
@Composable
fun TextDialog(
    title: String,
    value: String,
    confirm: String,
    onConfirm: (String) -> Unit,
    onDismiss: () -> Unit,
    blank: String? = null,
) {
    var text by remember { mutableStateOf(TextFieldValue(value, TextRange(0, value.length))) }
    val focus = remember { FocusRequester() }
    val ready = blank != null || text.text.isNotBlank()
    fun done() {
        if (!ready) return
        onDismiss()
        onConfirm(text.text.trim())
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title, style = MaterialTheme.typography.titleLarge) },
        text = {
            OutlinedTextField(
                text,
                { text = it },
                Modifier.fillMaxWidth().focusRequester(focus),
                placeholder = blank?.let { { Text(it) } },
                singleLine = true,
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                keyboardActions = KeyboardActions { done() },
            )
            LaunchedEffect(Unit) { focus.requestFocus() }
        },
        confirmButton = { TextButton(onClick = ::done, enabled = ready) { Text(confirm) } },
        dismissButton = { CancelButton(onDismiss) },
    )
}

/** Something that takes a while. A null [progress] means it cannot be told how long. Only Cancel closes it; a null [onCancel] means it has to finish. */
@Composable
fun ProgressDialog(title: String, progress: Float?, onCancel: (() -> Unit)?, detail: String? = null) {
    AlertDialog(
        onDismissRequest = {},
        properties = DialogProperties(dismissOnBackPress = false, dismissOnClickOutside = false),
        title = { Text(title, style = MaterialTheme.typography.titleLarge) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(Space.sm)) {
                if (progress == null) {
                    LinearProgressIndicator(Modifier.fillMaxWidth())
                } else {
                    LinearProgressIndicator(progress = { progress.coerceIn(0f, 1f) }, modifier = Modifier.fillMaxWidth())
                    Text(percent(progress), color = Palette.Foreground, style = MaterialTheme.typography.labelLarge)
                }
                if (detail != null) Hint(detail)
            }
        },
        confirmButton = { if (onCancel != null) CancelButton(onCancel) },
    )
}

@Composable
private fun CancelButton(onClick: () -> Unit) {
    TextButton(onClick) { Text(stringResource(R.string.shell_cancel), color = Palette.Foreground) }
}

/** A message that leaves by itself. */
@Composable
fun MessageBar(message: String?, onDismiss: () -> Unit, modifier: Modifier = Modifier) {
    val dismiss by rememberUpdatedState(onDismiss)
    LaunchedEffect(message) {
        if (message != null) {
            // Longer texts stay longer.
            delay(3000L + message.length * 50L)
            dismiss()
        }
    }
    if (message == null) return
    Row(
        modifier
            .fillMaxWidth()
            .padding(Space.sm)
            .clip(Radius.md)
            .background(Palette.Popover)
            .heightIn(min = Space.touch)
            .padding(start = Space.lg)
            .semantics { liveRegion = LiveRegionMode.Polite },
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            message,
            Modifier.weight(1f).padding(vertical = Space.sm),
            color = Palette.Foreground,
            style = MaterialTheme.typography.bodyMedium,
        )
        IconAction(R.drawable.ic_x, stringResource(R.string.shell_dismiss), onDismiss, tint = Palette.MutedForeground)
    }
}
