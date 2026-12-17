package org.labely.app.editor

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.labely.app.R
import org.labely.app.ui.IconButton
import org.labely.app.ui.theme.Ic
import org.labely.app.ui.theme.Palette
import org.labely.app.ui.theme.Type

/**
 * A label opened for printing (ADR-0058): the print sheet's form on a screen of its own, with
 * no canvas, inspector, undo or document menu. "Edit template" leaves it for the editor after
 * a confirmation; the design has no screen of its own for it, so it reuses the editor's top bar
 * and the print sheet's styles.
 */
@Composable
fun OperatorScreen(ed: EditorState, onClose: () -> Unit) {
    val doc = ed.doc ?: return
    var confirm by remember { mutableStateOf(false) }
    val close = {
        ed.clearProgress()
        onClose()
    }
    BackHandler(onBack = close)
    // The answers are this screen's: the editor starts from the document's own values.
    DisposableEffect(Unit) { onDispose { ed.clearAnswers() } }
    Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding().imePadding()) {
        Row(Modifier.fillMaxWidth().height(56.dp).padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(Ic.ChevLeft, stringResource(R.string.back), close, Palette.text)
            Column(Modifier.weight(1f).padding(horizontal = 6.dp)) {
                Text(doc.name, style = Type.nav, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(stringResource(R.string.operator_title), style = Type.small)
            }
            TextButton({ confirm = true }) { Text(stringResource(R.string.operator_edit), color = Palette.primary) }
        }
        Column(
            Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(horizontal = 20.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Text(stringResource(R.string.operator_subtitle), style = Type.caption.copy(color = Palette.muted))
            PrintForm(ed, operator = true)
        }
    }
    if (confirm) {
        ConfirmDialog(
            stringResource(R.string.operator_edit_title),
            stringResource(R.string.operator_edit_text),
            stringResource(R.string.operator_edit_confirm),
            onDismiss = { confirm = false },
        ) {
            confirm = false
            ed.editTemplate()
        }
    }
}
