package org.labely.app.editor

import android.content.Context
import android.graphics.Insets
import android.os.Looper
import android.view.View
import android.view.ViewGroup
import android.view.WindowInsets
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.ui.platform.ViewRootForTest
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getAllSemanticsNodes
import androidx.compose.ui.semantics.getOrNull
import androidx.test.core.app.ApplicationProvider
import java.time.Duration
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.labely.app.LabelyApplication
import org.labely.app.R
import org.labely.app.ui.theme.LabelyTheme
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36])
class OperatorScreenTest {
    private val context: Context = ApplicationProvider.getApplicationContext()
    private val app get() = (context as LabelyApplication).state

    /** Issue #275: the app draws edge to edge, so the screen keeps clear of the bars and the keyboard itself. */
    @Test
    fun staysClearOfTheSystemBarsAndTheKeyboard() {
        val looper = shadowOf(Looper.getMainLooper())
        app.newLabel(50.0, 30.0)
        val deadline = System.nanoTime() + 60_000_000_000L
        while (app.editor == null) {
            assertTrue("the label never opened", System.nanoTime() < deadline)
            looper.idleFor(Duration.ofMillis(10))
            Thread.sleep(1)
        }
        val ed = app.editor!!
        val activity = Robolectric.buildActivity(ComponentActivity::class.java).setup().get()
        activity.enableEdgeToEdge()
        activity.setContent { LabelyTheme(dark = false) { OperatorScreen(ed) {} } }
        looper.idle()
        fun find(v: View): View? = if (v is ViewRootForTest) v else (v as? ViewGroup)?.let { g -> (0 until g.childCount).firstNotNullOfOrNull { find(g.getChildAt(it)) } }
        val view = checkNotNull(find(activity.window.decorView))

        fun bounds(bottom: Int, ime: Int): Pair<Float, Float> {
            val insets = WindowInsets.Builder()
                .setInsets(WindowInsets.Type.statusBars(), Insets.of(0, TOP, 0, 0))
                .setInsets(WindowInsets.Type.navigationBars(), Insets.of(0, 0, 0, bottom))
                .setInsets(WindowInsets.Type.ime(), Insets.of(0, 0, 0, ime))
                .build()
            activity.window.decorView.dispatchApplyWindowInsets(insets)
            looper.idle()
            val nodes = (view as ViewRootForTest).semanticsOwner.getAllSemanticsNodes(mergingEnabled = true)
            val back = nodes.single { it.config.getOrNull(SemanticsProperties.ContentDescription)?.joinToString() == context.getString(R.string.back) }
            val form = nodes.single { it.config.getOrNull(SemanticsProperties.VerticalScrollAxisRange) != null }
            return back.boundsInRoot.top to view.height - form.boundsInRoot.bottom
        }
        val (top, _) = bounds(bottom = 0, ime = 0)
        assertTrue("the top bar is at $top", top >= TOP)
        assertEquals(BOTTOM.toFloat(), bounds(BOTTOM, 0).second, 1f)
        // The keyboard covers the navigation bar, so the two do not add up.
        assertEquals(IME.toFloat(), bounds(BOTTOM, IME).second, 1f)
    }

    private companion object {
        const val TOP = 40
        const val BOTTOM = 30
        const val IME = 150
    }
}
