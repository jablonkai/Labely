package org.labely.app.editor

import android.os.Looper
import android.view.View
import android.view.ViewGroup
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Row
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.ViewRootForTest
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getAllSemanticsNodes
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.unit.dp
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.labely.app.engine.Element
import org.labely.app.ui.IconButton
import org.labely.app.ui.Stepper
import org.labely.app.ui.theme.Ic
import org.labely.app.ui.theme.LabelyTheme
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/**
 * What a screen reader gets from the editor's custom controls (#184): labels, roles, selected
 * states and touch areas, read from the semantics tree of the composed content.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class AccessibilityTest {
    /** Composes [content] in an activity and returns its merged semantics nodes, as accessibility services see them. */
    private fun semantics(content: @Composable () -> Unit): List<SemanticsNode> {
        val activity = Robolectric.buildActivity(ComponentActivity::class.java).setup().get()
        activity.setContent { LabelyTheme(dark = false, content = content) }
        shadowOf(Looper.getMainLooper()).idle()
        fun find(v: View): ViewRootForTest? = v as? ViewRootForTest ?: (v as? ViewGroup)?.let { g -> (0 until g.childCount).firstNotNullOfOrNull { find(g.getChildAt(it)) } }
        val root = checkNotNull(find(activity.window.decorView))
        return root.semanticsOwner.getAllSemanticsNodes(mergingEnabled = true)
    }

    private fun SemanticsNode.label(): String? = config.getOrNull(SemanticsProperties.ContentDescription)?.joinToString()

    private fun List<SemanticsNode>.labelled(label: String): SemanticsNode = single { it.label() == label }

    private fun SemanticsNode.selected(): Boolean? = config.getOrNull(SemanticsProperties.Selected)

    private fun SemanticsNode.role(): Role? = config.getOrNull(SemanticsProperties.Role)

    /** The smaller side of the node's touch area, in dp. */
    private fun SemanticsNode.touchDp(): Float = touchBoundsInRoot.let { minOf(it.width, it.height) } / layoutInfo.density.density

    @Test
    fun swatchesAnnounceTheirColourAndTheChosenOne() {
        val nodes = semantics { LabelColorSwatches(LABEL_COLORS[1]) {} }
        val names = listOf("White", "Yellow", "Pink", "Blue", "Green", "Transparent")
        assertEquals(LABEL_COLORS.size, names.size)
        names.forEachIndexed { i, name ->
            val n = nodes.labelled(name)
            assertEquals(Role.RadioButton, n.role())
            assertEquals(name, i == 1, n.selected())
            assertTrue(name, n.touchDp() >= 48f)
        }
    }

    @Test
    fun aSwatchChoosesItsColour() {
        var chosen = 0
        val nodes = semantics { LabelColorSwatches(LABEL_COLORS[0]) { chosen = it } }
        nodes.labelled("Pink").config.getOrNull(SemanticsActions.OnClick)?.action?.invoke()
        assertEquals(LABEL_COLORS[2], chosen)
    }

    @Test
    fun everyTableCellAnnouncesItsPlaceTextAndSelection() {
        // Two rows, two columns; the second row is one merged block with no text.
        val raw = JSONObject(
            """{"column_widths":[1,1],"row_heights":[1,1],
                "cells":[[{"text":"Name"},{"text":""}],[{"text":""},{"text":""}]],
                "merges":[{"row":1,"col":0,"rows":1,"cols":2}]}""",
        )
        val t = TableModel(Element(1, "table", null, 0.0, 0.0, 10.0, 10.0, locked = false, hidden = false, raw = raw))
        var picked = -1 to -1
        val nodes = semantics { TableGrid(t, 1, 0) { y, x -> picked = y to x } }

        val name = nodes.labelled("Cell: row 1, column 1, Name")
        val empty = nodes.labelled("Cell: row 1, column 2, Empty")
        val merged = nodes.labelled("Cell: row 2, column 1, Empty")
        val covered = nodes.labelled("Cell: row 2, column 2, Empty")
        assertEquals(false, name.selected())
        assertEquals(false, empty.selected())
        assertEquals(true, merged.selected())
        assertEquals(true, covered.selected())
        listOf(name, empty, merged, covered).forEach {
            assertEquals(Role.Button, it.role())
            assertTrue(it.touchDp() >= 48f)
        }
        // The text is in the description only, not announced a second time.
        assertTrue(name.config.getOrNull(SemanticsProperties.Text).isNullOrEmpty())
        // A covered cell selects the origin of its block.
        covered.config.getOrNull(SemanticsActions.OnClick)?.action?.invoke()
        assertEquals(1 to 0, picked)
    }

    @Test
    fun smallIconButtonsAndTogglesHaveA48DpTouchArea() {
        val nodes = semantics {
            Row {
                IconButton(Ic.Minus, "minus", {}, size = 36.dp)
                IconButton(Ic.Plus, "plus", {}, size = 36.dp)
                Stepper("1", {}, {})
                Toggle(Ic.Bold, "bold", on = true) {}
            }
        }
        listOf("minus", "plus", "Decrease", "Increase", "bold").forEach { label ->
            val n = nodes.labelled(label)
            assertEquals(label, Role.Button, n.role())
            assertTrue(label, n.touchDp() >= 48f)
        }
        // The drawn button keeps its size, so the rows keep the design's layout.
        assertEquals(36f, nodes.labelled("minus").size.width / nodes.labelled("minus").layoutInfo.density.density, 0.01f)
        assertEquals(true, nodes.labelled("bold").selected())
    }
}
