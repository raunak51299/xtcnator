package com.xtc.imageviewer.ui

import android.graphics.Bitmap
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.core.net.toUri
import com.xtc.imageviewer.data.ImageLoader
import com.xtc.imageviewer.data.IndexedBook
import kotlinx.coroutines.launch
import androidx.compose.runtime.rememberCoroutineScope

@OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
@Composable
fun LibraryScreen(
    state: XtcAppState,
    onBack: () -> Unit,
    onChangeFolder: () -> Unit,
    onOpenBook: (IndexedBook) -> Unit,
) {
    val scope = rememberCoroutineScope()
    BackHandler { onBack() }
    Scaffold(
        containerColor = Color.Black,
        topBar = {
            TopAppBar(
                title = { Text("Library") },
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = Color.Black,
                    titleContentColor = Color.White,
                ),
                actions = {
                    if (state.indexing) {
                        CircularProgressIndicator(Modifier.size(20.dp), color = Color.White)
                    }
                },
            )
        },
    ) { padding ->
        Column(Modifier.fillMaxSize().padding(padding).padding(horizontal = 16.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = onChangeFolder) { Text("Change folder") }
                OutlinedButton(
                    enabled = state.treeUri != null && !state.indexing,
                    onClick = { scope.launch { state.reindex() } },
                ) { Text("Refresh") }
                OutlinedButton(onClick = onBack) { Text("Scanner") }
            }
            Spacer(Modifier.size(12.dp))
            state.lastError?.let { error ->
                Text("Index error: $error", color = MaterialTheme.colorScheme.error)
                Spacer(Modifier.size(8.dp))
            }
            if (state.treeUri == null) {
                Text("No folder chosen yet. Pick the folder holding your .xtcimg files (e.g. synced from the PC).")
            } else if (!state.indexing && state.books.isEmpty()) {
                Text("No .xtcimg books found in the selected folder (one subfolder level is scanned).")
            }
            LazyColumn(
                verticalArrangement = Arrangement.spacedBy(10.dp),
                contentPadding = PaddingValues(bottom = 24.dp),
                modifier = Modifier.fillMaxSize(),
            ) {
                items(state.books, key = { it.uri }) { book ->
                    Card(
                        colors = CardDefaults.cardColors(containerColor = Color(0xFF101010)),
                        modifier = Modifier.fillMaxWidth().clickable { onOpenBook(book) },
                    ) {
                        Column(Modifier.padding(14.dp)) {
                            Text(
                                book.title ?: book.fileName,
                                style = MaterialTheme.typography.titleMedium,
                                color = Color.White,
                            )
                            book.author?.let {
                                Text(it, style = MaterialTheme.typography.bodyMedium, color = Color(0xFFCCCCCC))
                            }
                            Spacer(Modifier.size(4.dp))
                            Text(
                                "book_id ${book.bookId} · ${book.manifest.images.size} images · ${book.fileName}",
                                style = MaterialTheme.typography.bodySmall,
                                fontFamily = FontFamily.Monospace,
                                color = Color(0xFF999999),
                            )
                            if (book.isDuplicate) {
                                Spacer(Modifier.size(4.dp))
                                Text(
                                    "⚠ Duplicate book_id — the most recently modified copy is used when scanning.",
                                    style = MaterialTheme.typography.bodySmall,
                                    color = Color(0xFFFFCC80),
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}

@OptIn(androidx.compose.material3.ExperimentalMaterial3Api::class)
@Composable
fun GalleryScreen(
    book: IndexedBook,
    onBack: () -> Unit,
    onOpenImage: (Int) -> Unit,
) {
    val context = LocalContext.current
    val resolver = context.contentResolver
    val images = book.manifest.images.sortedBy { it.id }
    BackHandler { onBack() }
    Scaffold(
        containerColor = Color.Black,
        topBar = {
            TopAppBar(
                title = {
                    Column {
                        Text(book.title ?: book.fileName)
                        Text(
                            "book_id ${book.bookId} · ${images.size} images",
                            style = MaterialTheme.typography.bodySmall,
                            fontFamily = FontFamily.Monospace,
                        )
                    }
                },
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = Color.Black,
                    titleContentColor = Color.White,
                ),
            )
        },
    ) { padding ->
        if (images.isEmpty()) {
            Box(Modifier.fillMaxSize().padding(padding), contentAlignment = Alignment.Center) {
                Text("No images in this bundle.")
            }
            return@Scaffold
        }
        LazyVerticalGrid(
            columns = GridCells.Fixed(3),
            contentPadding = PaddingValues(12.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
            modifier = Modifier.fillMaxSize().padding(padding).navigationBarsPadding(),
        ) {
            items(images, key = { it.id }) { entry ->
                val bitmap by produceState<Bitmap?>(
                    initialValue = null,
                    key1 = book.uri,
                    key2 = entry.id,
                ) {
                    value = ImageLoader.load(resolver, book.uri.toUri(), entry.file, maxDim = 320)
                }
                Column(
                    Modifier
                        .clickable { onOpenImage(entry.id) }
                        .background(Color(0xFF101010)),
                ) {
                    Box(
                        Modifier
                            .fillMaxWidth()
                            .aspectRatio(1f)
                            .background(Color.Black),
                        contentAlignment = Alignment.Center,
                    ) {
                        val bmp = bitmap
                        if (bmp != null) {
                            Image(
                                bitmap = bmp.asImageBitmap(),
                                contentDescription = entry.alt,
                                contentScale = ContentScale.Crop,
                                modifier = Modifier.fillMaxSize(),
                            )
                        } else {
                            Text("…", color = Color.White)
                        }
                    }
                    Column(Modifier.padding(horizontal = 6.dp, vertical = 4.dp)) {
                        Text(
                            "IMG ${entry.id}",
                            style = MaterialTheme.typography.bodySmall,
                            fontFamily = FontFamily.Monospace,
                            color = Color.White,
                        )
                        entry.page?.let {
                            Text(
                                "p. $it",
                                style = MaterialTheme.typography.bodySmall,
                                color = Color(0xFF999999),
                            )
                        }
                    }
                }
            }
        }
    }
}
