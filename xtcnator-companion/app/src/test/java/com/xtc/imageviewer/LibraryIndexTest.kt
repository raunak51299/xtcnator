package com.xtc.imageviewer

import com.xtc.imageviewer.data.CachedIndexEntry
import com.xtc.imageviewer.data.IndexedBook
import com.xtc.imageviewer.data.LibraryIndexLogic
import com.xtc.imageviewer.data.Manifest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class LibraryIndexTest {
    private fun cached(size: Long = 100L, modified: Long = 1000L) = CachedIndexEntry(
        uri = "content://tree/a.xtcimg",
        fileName = "a.xtcimg",
        size = size,
        lastModified = modified,
        bookId = "482910",
        manifestJson = """{"version":1,"book_id":"482910","images":[]}""",
    )

    @Test
    fun reindexWhenMissingOrChanged() {
        assertTrue(LibraryIndexLogic.shouldReindex(null, size = 100L, lastModified = 1000L))
        assertTrue(LibraryIndexLogic.shouldReindex(cached(), size = 101L, lastModified = 1000L))
        assertTrue(LibraryIndexLogic.shouldReindex(cached(), size = 100L, lastModified = 1001L))
    }

    @Test
    fun noReindexWhenUnchanged() {
        assertFalse(LibraryIndexLogic.shouldReindex(cached(), size = 100L, lastModified = 1000L))
    }

    private fun book(uri: String, modified: Long, size: Long = 100L) = IndexedBook(
        bookId = "482910",
        title = "Sapiens",
        author = null,
        uri = uri,
        fileName = uri.substringAfterLast('/'),
        size = size,
        lastModified = modified,
        manifest = Manifest(version = 1, book_id = "482910"),
    )

    @Test
    fun mostRecentlyModifiedWinsDuplicateBookIds() {
        val older = book("content://tree/old.xtcimg", modified = 1000L)
        val newer = book("content://tree/new.xtcimg", modified = 2000L)
        val winners = LibraryIndexLogic.winnersByBookId(listOf(older, newer))
        assertEquals("content://tree/new.xtcimg", winners["482910"]?.uri)

        val marked = LibraryIndexLogic.markDuplicates(listOf(older, newer))
        assertTrue(marked.first { it.uri == older.uri }.isDuplicate)
        assertFalse(marked.first { it.uri == newer.uri }.isDuplicate)
    }

    @Test
    fun distinctBooksAreNotDuplicates() {
        val a = book("content://tree/a.xtcimg", modified = 1000L)
        val b = book("content://tree/b.xtcimg", modified = 1000L).copy(bookId = "123456")
        val marked = LibraryIndexLogic.markDuplicates(listOf(a, b))
        assertTrue(marked.none { it.isDuplicate })
    }
}
