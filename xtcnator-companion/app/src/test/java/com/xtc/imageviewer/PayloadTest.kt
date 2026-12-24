package com.xtc.imageviewer

import com.xtc.imageviewer.scan.PayloadParser
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PayloadTest {
    @Test
    fun validPayloadSplitsBookAndImage() {
        val parsed = PayloadParser.parse("4829100004")
        assertEquals("482910", parsed?.bookId)
        assertEquals(4, parsed?.imageId)
        assertEquals("4829100004", parsed?.raw)
    }

    @Test
    fun leadingZerosPreservedInBookId() {
        val parsed = PayloadParser.parse("0001230007")
        assertEquals("000123", parsed?.bookId)
        assertEquals(7, parsed?.imageId)
        assertEquals(9999, PayloadParser.parse("9999999999")?.imageId)
    }

    @Test
    fun rejectsInvalidPayloads() {
        assertNull(PayloadParser.parse(null))
        assertNull(PayloadParser.parse(""))
        assertNull(PayloadParser.parse("482910004")) // 9 digits
        assertNull(PayloadParser.parse("48291000042")) // 11 digits
        assertNull(PayloadParser.parse("48291O0004")) // letter
        assertNull(PayloadParser.parse("482910 004")) // inner space
        assertNull(PayloadParser.parse("4829100000")) // image id 0 invalid (1-based)
        assertNull(PayloadParser.parse("https://example.invalid/4829100004"))
    }

    @Test
    fun trimsScannerWhitespace() {
        assertEquals("482910", PayloadParser.parse("  4829100004\n")?.bookId)
    }
}
