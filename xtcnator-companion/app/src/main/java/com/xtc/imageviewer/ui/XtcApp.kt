package com.xtc.imageviewer.ui

import android.app.Application
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.SystemClock
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.xtc.imageviewer.data.IndexedBook
import com.xtc.imageviewer.data.LibraryIndexLogic
import com.xtc.imageviewer.data.LibraryIndexStore
import com.xtc.imageviewer.data.ManifestParser
import com.xtc.imageviewer.data.SafFileInfo
import com.xtc.imageviewer.data.SafLibrary
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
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
    var indexing: Boolean by mutableStateOf(false)
    var lastError: String? by mutableStateOf(null)

    // Only touched on the main thread.
    private var folderBooks: List<IndexedBook> = emptyList()
    private val oneOffBooks = LinkedHashMap<String, IndexedBook>()
    private var indexGeneration = 0
    private val indexMutex = Mutex()

    private fun publish() {
        books = LibraryIndexLogic.merge(folderBooks, oneOffBooks.values)
    }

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

    /** Scans run one at a time and only the latest request is applied. */
    suspend fun reindex() {
        val generation = ++indexGeneration
        indexing = true
        lastError = null
        try {
            indexMutex.withLock {
                val tree = treeUri
                if (tree == null || generation != indexGeneration) return
                val found = withContext(Dispatchers.IO) { buildIndex(tree) }
                if (generation == indexGeneration) {
                    folderBooks = found
                    publish()
                }
            }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            if (generation == indexGeneration) lastError = e.message ?: "indexing failed"
        } finally {
            if (generation == indexGeneration) indexing = false
        }
    }

    /** Index one file opened externally (VIEW intent); null when unreadable. */
    suspend fun addSingleFile(uri: Uri): IndexedBook? {
        // I/O only on Dispatchers.IO; state merge back on the caller's
        // (main) dispatcher so Compose snapshot writes stay on-main.
        val loaded = withContext(Dispatchers.IO) {
            val resolver = appContext.contentResolver
            val info = SafLibrary.queryInfo(resolver, uri)
                ?: SafFileInfo(uri, uri.lastPathSegment ?: "unknown.xtcimg", -1L, 0L)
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
        oneOffBooks[book.uri] = book
        publish()
        return books.firstOrNull { it.uri == book.uri }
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
        return books
    }

    /** (parsed manifest, raw manifest text) or null when unreadable. */
    private fun readManifestFrom(uri: Uri): Pair<com.xtc.imageviewer.data.Manifest, String>? {
        return try {
            val source = SafLibrary.openSource(appContext.contentResolver, uri)
            try {
                source.readEntry("manifest.json", SafLibrary.MAX_MANIFEST_BYTES)
                    ?.let { ManifestParser.parse(it) to it.decodeToString() }
            } finally {
                (source as? Closeable)?.close()
            }
        } catch (e: Exception) {
            null
        }
    }
}

/** Keeps the library and the current screen across rotation. */
class XtcViewModel(application: Application) : AndroidViewModel(application) {
    val state = XtcAppState(application)
    var screen: Screen by mutableStateOf(Screen.Scanner)
    var openError: String? by mutableStateOf(null)
    private var handledIntent: Uri? = null

    init {
        reindex()
    }

    fun reindex() {
        viewModelScope.launch { state.reindex() }
    }

    fun changeFolder(uri: Uri) {
        state.persistTree(uri)
        reindex()
    }

    /** Open a VIEW intent's file once, not again on every activity recreation. */
    fun openExternal(uri: Uri) {
        if (uri == handledIntent) return
        handledIntent = uri
        viewModelScope.launch {
            val book = state.addSingleFile(uri)
            val first = book?.manifest?.images?.minByOrNull { it.id }
            when {
                book == null -> openError =
                    "This file couldn't be opened. It isn't a readable .xtcimg bundle."
                first == null -> openError = "This bundle has no images."
                else -> screen = Screen.Viewer(book, first.id)
            }
        }
    }
}

@Composable
fun XtcApp(viewModel: XtcViewModel) {
    val context = LocalContext.current
    val state = viewModel.state
    var screen by viewModel::screen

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
            viewModel.changeFolder(uri)
        }
    }

    viewModel.openError?.let { message ->
        AlertDialog(
            onDismissRequest = { viewModel.openError = null },
            confirmButton = {
                TextButton(onClick = { viewModel.openError = null }) { Text("OK") }
            },
            text = { Text(message) },
        )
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
            onReindex = viewModel::reindex,
        )
        is Screen.Library -> LibraryScreen(
            state = state,
            onReindex = viewModel::reindex,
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
