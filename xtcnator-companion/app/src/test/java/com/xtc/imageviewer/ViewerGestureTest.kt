package com.xtc.imageviewer

import androidx.compose.ui.geometry.Offset
import com.xtc.imageviewer.ui.clampPanOffset
import com.xtc.imageviewer.ui.pinchZoom
import org.junit.Assert.assertEquals
import org.junit.Test

class ViewerGestureTest {
    @Test
    fun pinchZoomClampsTo1To6() {
        assertEquals(1f, pinchZoom(1f, 0.5f), 0.001f)
        assertEquals(2f, pinchZoom(1f, 2f), 0.001f)
        assertEquals(6f, pinchZoom(4f, 3f), 0.001f)
        assertEquals(1f, pinchZoom(1.2f, 0.5f), 0.001f)
    }

    @Test
    fun panClampsToHalfOverflow() {
        // 1000x800 container at 2x: max |pan| = (500, 400).
        assertEquals(
            Offset(500f, -400f),
            clampPanOffset(Offset(900f, -900f), zoom = 2f, containerW = 1000, containerH = 800),
        )
        assertEquals(
            Offset(10f, 20f),
            clampPanOffset(Offset(10f, 20f), zoom = 2f, containerW = 1000, containerH = 800),
        )
    }

    @Test
    fun panResetsAtUnityZoom() {
        assertEquals(
            Offset.Zero,
            clampPanOffset(Offset(300f, 300f), zoom = 1f, containerW = 1000, containerH = 800),
        )
        assertEquals(
            Offset.Zero,
            clampPanOffset(Offset(300f, 300f), zoom = 1.05f, containerW = 1000, containerH = 800),
        )
    }
}
