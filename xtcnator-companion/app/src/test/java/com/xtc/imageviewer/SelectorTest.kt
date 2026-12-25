package com.xtc.imageviewer

import com.xtc.imageviewer.scan.CodeDetection
import com.xtc.imageviewer.scan.CodeSelector
import com.xtc.imageviewer.scan.uprightFrameSize
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class SelectorTest {
    @Test
    fun picksCodeClosestToFrameCenter() {
        // Two-card page: IMG 04 (left) + IMG 05 (right); user aimed at IMG 05.
        val detections = listOf(
            CodeDetection("4829100004", centerX = 200f, centerY = 400f, area = 900f),
            CodeDetection("4829100005", centerX = 830f, centerY = 410f, area = 900f),
        )
        val picked = CodeSelector.selectClosestToCenter(detections, 640f, 360f)
        assertEquals("4829100005", picked?.payload)
    }

    @Test
    fun tieBreaksToLargerBox() {
        val detections = listOf(
            CodeDetection("1111110001", centerX = 500f, centerY = 360f, area = 100f),
            CodeDetection("2222220002", centerX = 540f, centerY = 360f, area = 400f),
        )
        // Both 20px-equidistant horizontally from center 520: larger wins.
        val picked = CodeSelector.selectClosestToCenter(detections, 520f, 360f)
        assertEquals("2222220002", picked?.payload)
    }

    @Test
    fun uprightFrameSizeFollowsSensorRotation() {
        assertEquals(720 to 1280, uprightFrameSize(1280, 720, 90))
        assertEquals(720 to 1280, uprightFrameSize(1280, 720, 270))
        assertEquals(1280 to 720, uprightFrameSize(1280, 720, 180))
    }

    @Test
    fun emptyReturnsNull() {
        assertNull(CodeSelector.selectClosestToCenter(emptyList(), 100f, 100f))
    }
}
