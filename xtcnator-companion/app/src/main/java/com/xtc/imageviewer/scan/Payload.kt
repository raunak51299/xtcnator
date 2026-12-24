package com.xtc.imageviewer.scan

/** A parsed companion-code payload: `BBBBBBIIII`. */
data class ScannedPayload(
    /** 6-digit zero-padded book id, kept as a string (leading zeros matter). */
    val bookId: String,
    /** 1-based image id (1..9999). */
    val imageId: Int,
    val raw: String,
)

/**
 * Strict protocol parser for scanned codes. Accepts exactly
 * `^\d{10}$` (after trimming scanner whitespace): 6-digit book id +
 * 4-digit image id. Image id 0 is invalid (ids are 1-based).
 */
object PayloadParser {
    private val PATTERN = Regex("^\\d{10}$")

    fun parse(raw: String?): ScannedPayload? {
        val text = raw?.trim() ?: return null
        if (!PATTERN.matches(text)) return null
        val imageId = text.substring(6).toInt()
        if (imageId == 0) return null
        return ScannedPayload(bookId = text.substring(0, 6), imageId = imageId, raw = text)
    }
}
