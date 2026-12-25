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
    /** True when another copy of this book was modified later. */
    val isDuplicate: Boolean = false,
    /** True when a different book has the same 6-digit book_id. */
    val sharesBookId: Boolean = false,
)

/** What a scanned code refers to in the current library. */
sealed interface ScanResolution {
    data class Open(val book: IndexedBook) : ScanResolution
    /** Different books share the id; the user has to pick. */
    data class Choose(val books: List<IndexedBook>) : ScanResolution
    data class MissingImage(val book: IndexedBook) : ScanResolution
    data object UnknownBook : ScanResolution
}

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

    /** Copies of one book agree on id, title and author. */
    private fun identity(book: IndexedBook): List<String> = listOf(
        book.bookId,
        (book.title ?: book.fileName).trim().lowercase(),
        book.author.orEmpty().trim().lowercase(),
    )

    private val newest = compareBy<IndexedBook> { it.lastModified }.thenBy { it.size }

    /** One entry per distinct book: its newest copy (ties: larger file). */
    private fun newestCopies(books: List<IndexedBook>): List<IndexedBook> =
        books.groupBy(::identity).values.map { it.maxWithOrNull(newest)!! }

    /** Flag older copies and book_ids shared by different books. */
    fun markDuplicates(books: List<IndexedBook>): List<IndexedBook> {
        val current = newestCopies(books)
        val currentUris = current.mapTo(HashSet()) { it.uri }
        val shared = current.groupBy { it.bookId }.filterValues { it.size > 1 }.keys
        return books.map { book ->
            book.copy(
                isDuplicate = book.uri !in currentUris,
                sharesBookId = book.bookId in shared,
            )
        }
    }

    /** Folder books plus externally opened files the folder doesn't contain. */
    fun merge(folder: List<IndexedBook>, oneOff: Collection<IndexedBook>): List<IndexedBook> {
        val folderUris = folder.mapTo(HashSet()) { it.uri }
        return markDuplicates(folder + oneOff.filter { it.uri !in folderUris })
    }

    fun resolveScan(books: List<IndexedBook>, bookId: String, imageId: Int): ScanResolution {
        val candidates = newestCopies(books.filter { it.bookId == bookId })
        if (candidates.isEmpty()) return ScanResolution.UnknownBook
        val withImage = candidates.filter { book -> book.manifest.images.any { it.id == imageId } }
        return when (withImage.size) {
            0 -> ScanResolution.MissingImage(candidates.maxWithOrNull(newest)!!)
            1 -> ScanResolution.Open(withImage.single())
            else -> ScanResolution.Choose(withImage.sortedWith(newest.reversed()))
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
