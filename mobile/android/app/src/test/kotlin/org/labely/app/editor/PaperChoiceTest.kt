package org.labely.app.editor

import android.content.Context
import android.os.Looper
import android.view.View
import android.view.ViewGroup
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.ViewRootForTest
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getAllSemanticsNodes
import androidx.compose.ui.semantics.getOrNull
import androidx.test.core.app.ApplicationProvider
import java.time.Duration
import kotlinx.coroutines.launch
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.labely.app.LabelyApplication
import org.labely.app.PRESET_SIZES
import org.labely.app.R
import org.labely.app.engine.Paper
import org.labely.app.ui.settings.SettingsScreen
import org.labely.app.ui.theme.LabelyTheme
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.android.controller.ActivityController
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowChoreographer
import org.robolectric.shadows.ShadowDialog

/** Issue #288: the paper library for a new label, and the automatic paper in Settings, as on iOS. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w411dp-h4000dp")
class PaperChoiceTest {
    private val context: Context = ApplicationProvider.getApplicationContext()
    private val app get() = (context as LabelyApplication).state
    private val looper = shadowOf(Looper.getMainLooper())
    private var controller: ActivityController<ComponentActivity>? = null

    /** A sheet animates on and on: draw frames only as the clock moves, or the looper never idles. */
    @Before
    fun framesFollowTheClock() {
        ShadowChoreographer.setPaused(true)
        ShadowChoreographer.setFrameDelay(Duration.ofMillis(16))
    }

    /** Closes the sheets with their activity, so their animations do not run on into other tests. */
    @After
    fun close() {
        controller?.close()
        looper.idleFor(Duration.ofMillis(500))
    }

    private fun show(content: @Composable () -> Unit): ComponentActivity {
        val activity = Robolectric.buildActivity(ComponentActivity::class.java).also { controller = it }.setup().get()
        activity.setContent { LabelyTheme(dark = false, content = content) }
        looper.idleFor(Duration.ofMillis(500))
        return activity
    }

    private fun nodes(root: View): List<SemanticsNode> {
        fun find(v: View): ViewRootForTest? = v as? ViewRootForTest ?: (v as? ViewGroup)?.let { g -> (0 until g.childCount).firstNotNullOfOrNull { find(g.getChildAt(it)) } }
        // A sheet that just opened has no content yet, and asking for its nodes throws.
        return runCatching { find(root)?.semanticsOwner?.getAllSemanticsNodes(mergingEnabled = true) }.getOrNull().orEmpty()
    }

    private fun wait(what: String, done: () -> Boolean) {
        val deadline = System.nanoTime() + 60_000_000_000L
        while (!done()) {
            assertTrue(what, System.nanoTime() < deadline)
            looper.idleFor(Duration.ofMillis(10))
            Thread.sleep(1)
        }
    }

    /** Taps the node with [text], in the window [root] gives, once it is there. */
    private fun tap(text: String, root: () -> View) {
        fun node() = nodes(root()).firstOrNull { n ->
            n.config.getOrNull(SemanticsActions.OnClick) != null && n.config.getOrNull(SemanticsProperties.Text).orEmpty().any { it.text == text }
        }
        wait("no $text") { node() != null }
        node()!!.config.getOrNull(SemanticsActions.OnClick)!!.action!!.invoke()
        looper.idleFor(Duration.ofMillis(500))
    }

    private fun sheet(): View = ShadowDialog.getLatestDialog().window!!.decorView

    @Test
    fun aNewLabelTakesThePaperOfTheLibraryWithItsCorners() {
        var papers = emptyList<Paper>()
        app.scope.launch { papers = Paper.list(app.engine.call("paper.list")) }
        wait("no papers") { papers.isNotEmpty() }
        val paper = papers.first { it.cornerRadiusMm > 0 && (it.widthMm to it.heightMm) != PRESET_SIZES[0] }

        var chosen: List<Any>? = null
        show {
            LabelSheet(app, "New", "Make", Triple(PRESET_SIZES[0].first, PRESET_SIZES[0].second, "gap"), {}) { w, h, media, radius -> chosen = listOf(w, h, media, radius) }
        }
        val first = sheet()
        tap(context.getString(R.string.paper_library)) { first }
        tap(paper.name) { sheet() }
        tap("Make") { first }
        assertEquals(listOf<Any>(paper.widthMm, paper.heightMm, paper.media, paper.cornerRadiusMm), chosen)

        app.newLabel(paper.widthMm, paper.heightMm, paper.media, paper.cornerRadiusMm)
        wait("the label never opened") { app.editor != null }
        assertEquals(paper.cornerRadiusMm, app.editor!!.doc!!.label.cornerRadiusMm, 1e-6)
    }

    @Test
    fun settingsShowTheAutomaticPaper() {
        val activity = show { SettingsScreen(app) }
        val texts = nodes(activity.window.decorView).flatMap { it.config.getOrNull(SemanticsProperties.Text).orEmpty() }.map { it.text }
        assertTrue(texts.toString(), context.getString(R.string.paper_auto_apply) in texts)
    }
}
