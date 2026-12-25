package com.xtc.imageviewer.scan

/** One detected DataMatrix in a camera frame, in frame coordinates. */
data class CodeDetection(
    val payload: String,
    val centerX: Float,
    val centerY: Float,
    /** Bounding-box area in px^2 (tie-breaker only). */
    val area: Float = 0f,
)

/**
 * ML Kit reports boxes in the upright image, while the sensor frame is
 * sideways at 90/270 degrees. Returns (width, height) of the upright one.
 */
fun uprightFrameSize(width: Int, height: Int, rotationDegrees: Int): Pair<Int, Int> =
    if (rotationDegrees % 180 == 0) width to height else height to width

/**
 * Multi-code selection for two-card pages (e.g. IMG 04 + IMG 05 on one
 * e-ink page): pick the detection whose bounding-box center is closest
 * to the frame center (the visual reticle). Ties go to the larger box.
 */
object CodeSelector {
    fun selectClosestToCenter(
        detections: List<CodeDetection>,
        frameCenterX: Float,
        frameCenterY: Float,
    ): CodeDetection? = detections.minWithOrNull(
        compareBy<CodeDetection> { d ->
            val dx = d.centerX - frameCenterX
            val dy = d.centerY - frameCenterY
            dx * dx + dy * dy
        }.thenByDescending { it.area }
    )
}
