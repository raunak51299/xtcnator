package com.xtc.imageviewer.data

import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import java.io.File

/** One `.xtcimg` file seen in the library folder, parsed once. */
data class IndexedBook(
    val bookId: String,
    val title: String?,
    val author: String?,
    /** SAF document Uri as a string (persisted permission required). */
    val uri: String,
    val fileName: String,
    val size: Long,
    val lastModified: Long,
    val manifest: Manifest,
    /** True when another file with the same book_id was modified later. */
    val isDuplicate: Boolean = false,
)

/** On-disk index cache entry (one per .xtcimg file). */
@Serializable
data class CachedIndexEntry(
    val uri: String,
    val fileName: String,
    val size: Long,
    val lastModified: Long,
    val bookId: String,
    val title: String? = null,
    val author: String? = null,
    val imageCount: Int = 0,
    /** Raw manifest.json text so cold launches need no re-parse of zips. */
    val manifestJson: String,
)

object LibraryIndexLogic {
    /** Re-index when the file identity changed since it was cached. */
    fun shouldReindex(cached: CachedIndexEntry?, size: Long, lastModified: Long): Boolean =
        cached == null || cached.size != size || cached.lastModified != lastModified

    /** Winner per book_id: most recently modified (ties: larger file). */
    fun winnersByBookId(books: List<IndexedBook>): Map<String, IndexedBook> =
        books.groupBy { it.bookId }.mapValues { (_, group) ->
            group.maxWithOrNull(
                compareBy<IndexedBook> { it.lastModified }.thenBy { it.size }
            )!!
        }

    /** Flag every non-winner sharing a book_id as a duplicate. */
    fun markDuplicates(books: List<IndexedBook>): List<IndexedBook> {
        val winners = winnersByBookId(books)
        return books.map { book ->
            if (book.bookId in winners && winners.getValue(book.bookId).uri != book.uri) {
                book.copy(isDuplicate = true)
            } else {
                book
            }
        }
    }
}

/**
 * Small JSON cache in `cacheDir` mapping document Uri -> parsed
 * manifest, so cold launches list the library instantly and only
 * new/modified .xtcimg files are re-opened.
 */
class LibraryIndexStore(private val cacheDir: File) {
    private val json = Json { ignoreUnknownKeys = true }
    private val file = File(cacheDir, "xtcimg-index-cache.json")

    fun load(): Map<String, CachedIndexEntry> {
        if (!file.isFile) return emptyMap()
        return try {
            val entries = json.decodeFromString<List<CachedIndexEntry>>(file.readText())
            entries.associateBy { it.uri }
        } catch (e: Exception) {
            emptyMap()
        }
    }

    fun save(entries: Collection<CachedIndexEntry>) {
        try {
            cacheDir.mkdirs()
            val tmp = File(cacheDir, "xtcimg-index-cache.json.tmp")
            tmp.writeText(json.encodeToString(entries.toList()))
            if (!tmp.renameTo(file)) {
                tmp.copyTo(file, overwrite = true)
                tmp.delete()
            }
        } catch (e: Exception) {
            // Cache is best-effort; a failed write only costs a rescan.
        }
    }
}
