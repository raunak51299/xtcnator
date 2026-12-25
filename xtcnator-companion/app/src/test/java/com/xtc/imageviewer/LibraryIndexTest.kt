package com.xtc.imageviewer

import com.xtc.imageviewer.data.CachedIndexEntry
import com.xtc.imageviewer.data.IndexedBook
import com.xtc.imageviewer.data.LibraryIndexLogic
import com.xtc.imageviewer.data.Manifest
import com.xtc.imageviewer.data.ManifestImage
import com.xtc.imageviewer.data.ScanResolution
import com.xtc.imageviewer.data.imageCacheKey
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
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
        val older = book("content://tree/old.xtcimg", modified = 1000L).withImages(1)
        val newer = book("content://tree/new.xtcimg", modified = 2000L).withImages(1)
        assertEquals(
            ScanResolution.Open(newer),
            LibraryIndexLogic.resolveScan(listOf(older, newer), "482910", 1),
        )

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

    private fun IndexedBook.withImages(vararg ids: Int) = copy(
        manifest = manifest.copy(images = ids.map { ManifestImage(it, "$it.png") }),
    )

    @Test
    fun differentBooksSharingAnIdAskTheUser() {
        val sapiens = book("content://tree/a.xtcimg", modified = 1000L).withImages(1, 2)
        val dune = book("content://tree/b.xtcimg", modified = 2000L)
            .copy(title = "Dune").withImages(1)
        val books = LibraryIndexLogic.markDuplicates(listOf(sapiens, dune))
        assertTrue(books.all { it.sharesBookId && !it.isDuplicate })

        val both = LibraryIndexLogic.resolveScan(books, "482910", 1) as ScanResolution.Choose
        assertEquals(listOf("Dune", "Sapiens"), both.books.map { it.title })
        // Only one of them has image 2, so there is nothing to ask.
        val one = LibraryIndexLogic.resolveScan(books, "482910", 2) as ScanResolution.Open
        assertEquals("Sapiens", one.book.title)
    }

    @Test
    fun missingImageAndUnknownBookAreReported() {
        val books = listOf(book("content://tree/a.xtcimg", modified = 1000L).withImages(1))
        assertTrue(
            LibraryIndexLogic.resolveScan(books, "482910", 9) is ScanResolution.MissingImage
        )
        assertEquals(
            ScanResolution.UnknownBook,
            LibraryIndexLogic.resolveScan(books, "000000", 1),
        )
    }

    @Test
    fun externallyOpenedFilesSurviveAFolderScan() {
        val folder = book("content://tree/a.xtcimg", modified = 1000L)
        val external = book("content://downloads/b.xtcimg", modified = 0L).copy(title = "Dune")
        val merged = LibraryIndexLogic.merge(listOf(folder), listOf(external, folder))
        assertEquals(listOf(folder.uri, external.uri), merged.map { it.uri })
    }

    @Test
    fun imageCacheKeyChangesWhenTheBundleIsReExported() {
        val before = imageCacheKey("content://a", 100L, 1000L, "1.png", 320)
        assertNotEquals(before, imageCacheKey("content://a", 101L, 1000L, "1.png", 320))
        assertNotEquals(before, imageCacheKey("content://a", 100L, 2000L, "1.png", 320))
    }
}
