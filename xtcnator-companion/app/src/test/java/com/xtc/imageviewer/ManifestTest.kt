package com.xtc.imageviewer

import com.xtc.imageviewer.data.ManifestParser
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class ManifestTest {
    private fun parse(json: String) = ManifestParser.parse(json.encodeToByteArray())

    @Test
    fun parsesFullSchema() {
        val m = parse(
            """{"version":1,"book_id":"482910","title":"Sapiens","author":"Yuval Noah Harari",""" +
                """"images":[{"id":1,"file":"img/0001.jpg","page":17,"chapter":"Chapter 1","alt":"Map of ..."},""" +
                """{"id":2,"file":"img/0002.png","page":18,"chapter":"Chapter 1","alt":null}]}"""
        )
        assertEquals(1, m.version)
        assertEquals("482910", m.book_id)
        assertEquals("Sapiens", m.title)
        assertEquals("Yuval Noah Harari", m.author)
        assertEquals(2, m.images.size)
        assertEquals(17, m.images[0].page)
        assertEquals("Chapter 1", m.images[0].chapter)
        assertEquals("Map of ...", m.images[0].alt)
        assertNull(m.images[1].alt)
    }

    @Test
    fun optionalFieldsMayBeAbsent() {
        val m = parse("""{"version":1,"book_id":"000123","images":[{"id":7,"file":"img/0007.webp"}]}""")
        assertNull(m.title)
        assertNull(m.author)
        assertNull(m.images[0].page)
        assertNull(m.images[0].chapter)
        assertNull(m.images[0].alt)
    }

    @Test
    fun unknownFieldsIgnored() {
        val m = parse(
            """{"version":1,"book_id":"482910","future_field":{"x":1},""" +
                """"images":[{"id":1,"file":"img/0001.jpg","extra":"ignored"}]}"""
        )
        assertEquals(1, m.images.size)
    }

    @Test
    fun rejectsUnsafePaths() {
        val evil = listOf(
            "../secret.jpg",
            "img/../../secret.jpg",
            "/absolute.jpg",
            "img\\windows.jpg",
            "",
        )
        for (path in evil) {
            assertThrows("path '$path' must be rejected", IllegalArgumentException::class.java) {
                parse(
                    """{"version":1,"book_id":"482910","images":[{"id":1,"file":"$path"}]}"""
                )
            }
        }
        assertTrue(ManifestParser.isSafeArchivePath("img/0001.jpg"))
        assertTrue(ManifestParser.isSafeArchivePath("img/sub dir/a b.png"))
    }

    @Test
    fun rejectsBadBookIdAndVersion() {
        assertThrows(IllegalArgumentException::class.java) {
            parse("""{"version":1,"book_id":"123","images":[]}""")
        }
        assertThrows(IllegalArgumentException::class.java) {
            parse("""{"version":2,"book_id":"482910","images":[]}""")
        }
    }
}
