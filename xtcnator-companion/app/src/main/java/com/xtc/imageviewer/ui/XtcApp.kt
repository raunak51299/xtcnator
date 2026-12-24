package com.xtc.imageviewer.ui

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.SystemClock
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import com.xtc.imageviewer.data.IndexedBook
import com.xtc.imageviewer.data.LibraryIndexLogic
import com.xtc.imageviewer.data.LibraryIndexStore
import com.xtc.imageviewer.data.ManifestParser
import com.xtc.imageviewer.data.SafLibrary
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.Closeable

sealed interface Screen {
    data object Scanner : Screen
    data object Library : Screen
    data class Gallery(val book: IndexedBook, val fromLibrary: Boolean) : Screen
    data class Viewer(val book: IndexedBook, val imageId: Int) : Screen
}

/** App-scoped state: persisted tree Uri, indexed books, scan cooldown. */
class XtcAppState(context: Context) {
    private val appContext = context.applicationContext
    private val prefs = appContext.getSharedPreferences("xtc-image-viewer", Context.MODE_PRIVATE)
    private val store = LibraryIndexStore(appContext.cacheDir)

    var treeUri: Uri? by mutableStateOf(
        prefs.getString("tree_uri", null)?.let { Uri.parse(it) }
    )
    var books: List<IndexedBook> by mutableStateOf(emptyList())
    var byBookId: Map<String, IndexedBook> by mutableStateOf(emptyMap())
    var indexing: Boolean by mutableStateOf(false)
    var lastError: String? by mutableStateOf(null)

    /** Last code that opened the viewer (raw payload -> uptime ms). */
    var lastOpenedCode: Pair<String, Long>? by mutableStateOf(null)

    fun persistTree(uri: Uri) {
        prefs.edit().putString("tree_uri", uri.toString()).apply()
        treeUri = uri
    }

    fun recordOpened(raw: String) {
        lastOpenedCode = raw to SystemClock.uptimeMillis()
    }

    /** True when `raw` opened the viewer within the last 800 ms. */
    fun inCooldown(raw: String): Boolean {
        val (code, at) = lastOpenedCode ?: return false
        return code == raw && SystemClock.uptimeMillis() - at < 800L
    }

    suspend fun reindex() {
        val tree = treeUri ?: return
        indexing = true
        lastError = null
        try {
            val marked = withContext(Dispatchers.IO) { buildIndex(tree) }
            books = marked
            byBookId = LibraryIndexLogic.winnersByBookId(marked)
        } catch (e: Exception) {
            lastError = e.message ?: "indexing failed"
        } finally {
            indexing = false
        }
    }

    /** Index one file opened externally (VIEW intent / picker). */
    suspend fun addSingleFile(uri: Uri): IndexedBook? {
        // I/O only on Dispatchers.IO; state merge back on the caller's
        // (main) dispatcher so Compose snapshot writes stay on-main.
        val loaded = withContext(Dispatchers.IO) {
            val resolver = appContext.contentResolver
            val info = SafLibrary.queryInfo(resolver, uri) ?: return@withContext null
            val (manifest, _) = readManifestFrom(uri) ?: return@withContext null
            info to manifest
        } ?: return null
        val (info, manifest) = loaded
        val book = IndexedBook(
            bookId = manifest.book_id,
            title = manifest.title,
            author = manifest.author,
            uri = uri.toString(),
            fileName = info.name,
            size = info.size,
            lastModified = info.lastModified,
            manifest = manifest,
        )
        val merged = LibraryIndexLogic.markDuplicates(books.filter { it.uri != uri.toString() } + book)
        books = merged
        byBookId = LibraryIndexLogic.winnersByBookId(merged)
        return merged.firstOrNull { it.uri == uri.toString() }
    }

    private fun buildIndex(tree: Uri): List<com.xtc.imageviewer.data.IndexedBook> {
        val resolver = appContext.contentResolver
        val files = SafLibrary.listXtcimgFiles(resolver, tree)
        val cached = store.load()
        val entries = mutableListOf<com.xtc.imageviewer.data.CachedIndexEntry>()
        val books = mutableListOf<IndexedBook>()

        for (file in files) {
            val cachedEntry = cached[file.uri.toString()]
            if (cachedEntry != null &&
                !LibraryIndexLogic.shouldReindex(cachedEntry, file.size, file.lastModified)
            ) {
                val manifest = try {
                    ManifestParser.parse(cachedEntry.manifestJson.encodeToByteArray())
                } catch (e: Exception) {
                    null
                }
                if (manifest != null) {
                    books.add(
                        IndexedBook(
                            bookId = manifest.book_id,
                            title = manifest.title,
                            author = manifest.author,
                            uri = file.uri.toString(),
                            fileName = file.name,
                            size = file.size,
                            lastModified = file.lastModified,
                            manifest = manifest,
                        )
                    )
                    entries.add(cachedEntry)
                    continue
                }
            }
            val (manifest, manifestText) = readManifestFrom(file.uri) ?: continue
            entries.add(
                com.xtc.imageviewer.data.CachedIndexEntry(
                    uri = file.uri.toString(),
                    fileName = file.name,
                    size = file.size,
                    lastModified = file.lastModified,
                    bookId = manifest.book_id,
                    title = manifest.title,
                    author = manifest.author,
                    imageCount = manifest.images.size,
                    manifestJson = manifestText,
                )
            )
            books.add(
                IndexedBook(
                    bookId = manifest.book_id,
                    title = manifest.title,
                    author = manifest.author,
                    uri = file.uri.toString(),
                    fileName = file.name,
                    size = file.size,
                    lastModified = file.lastModified,
                    manifest = manifest,
                )
            )
        }
        store.save(entries)
        return LibraryIndexLogic.markDuplicates(books)
    }

    /** (parsed manifest, raw manifest text) or null when unreadable. */
    private fun readManifestFrom(uri: Uri): Pair<com.xtc.imageviewer.data.Manifest, String>? {
        val resolver = appContext.contentResolver
        val source = SafLibrary.openSource(resolver, uri)
        return try {
            val bytes = source.readEntry("manifest.json", SafLibrary.MAX_MANIFEST_BYTES)
                ?: return null
            ManifestParser.parse(bytes) to bytes.decodeToString()
        } catch (e: Exception) {
            null
        } finally {
            (source as? Closeable)?.close()
        }
    }
}

@Composable
fun XtcApp(intentUri: Uri?) {
    val context = LocalContext.current
    val state = remember { XtcAppState(context) }
    val scope = rememberCoroutineScope()
    var screen: Screen by remember { mutableStateOf(Screen.Scanner) }

    val folderLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.OpenDocumentTree()
    ) { uri ->
        if (uri != null) {
            try {
                context.contentResolver.takePersistableUriPermission(
                    uri, Intent.FLAG_GRANT_READ_URI_PERMISSION
                )
            } catch (e: Exception) {
                // Provider refused persistence; the grant still lasts
                // for this session and the user can re-pick.
            }
            state.persistTree(uri)
            scope.launch { state.reindex() }
        }
    }

    LaunchedEffect(Unit) {
        if (state.treeUri != null) state.reindex()
    }
    LaunchedEffect(intentUri) {
        if (intentUri != null) {
            val book = state.addSingleFile(intentUri)
            val first = book?.manifest?.images?.minByOrNull { it.id }
            if (book != null && first != null) {
                screen = Screen.Viewer(book, first.id)
            }
        }
    }

    when (val current = screen) {
        is Screen.Scanner -> ScannerScreen(
            state = state,
            onOpenLibrary = { screen = Screen.Library },
            onPickFolder = { folderLauncher.launch(null) },
            onOpenImage = { book, imageId ->
                state.recordOpened(
                    book.bookId + imageId.toString().padStart(4, '0')
                )
                screen = Screen.Viewer(book, imageId)
            },
        )
        is Screen.Library -> LibraryScreen(
            state = state,
            onBack = { screen = Screen.Scanner },
            onChangeFolder = { folderLauncher.launch(null) },
            onOpenBook = { book -> screen = Screen.Gallery(book, fromLibrary = true) },
        )
        is Screen.Gallery -> GalleryScreen(
            book = current.book,
            // Back: to Library when opened from there, else to the
            // live scanner (capture mode) when opened from the viewer.
            onBack = {
                screen = if (current.fromLibrary) Screen.Library else Screen.Scanner
            },
            onOpenImage = { imageId ->
                screen = Screen.Viewer(current.book, imageId)
            },
        )
        is Screen.Viewer -> {
            // Returning to the scanner restarts the 800ms cooldown for
            // the code that opened this viewer, so the still-visible
            // code on the e-ink screen does not instantly re-trigger.
            val backToScanner: () -> Unit = {
                state.recordOpened(
                    current.book.bookId + current.imageId.toString().padStart(4, '0')
                )
                screen = Screen.Scanner
            }
            BackHandler { backToScanner() }
            ViewerScreen(
                book = current.book,
                initialImageId = current.imageId,
                onBackToScanner = backToScanner,
                onOpenGallery = {
                    screen = Screen.Gallery(current.book, fromLibrary = false)
                },
            )
        }
    }
}
