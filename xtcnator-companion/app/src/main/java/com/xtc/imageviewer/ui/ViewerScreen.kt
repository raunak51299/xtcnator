package com.xtc.imageviewer.ui

import android.graphics.Bitmap
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.rememberTransformableState
import androidx.compose.foundation.gestures.transformable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.core.net.toUri
import com.xtc.imageviewer.data.ImageLoader
import com.xtc.imageviewer.data.IndexedBook

/** Alt text worth showing under the image, or null for boilerplate ("image", filenames...). */
private fun meaningfulAlt(alt: String?): String? {
    val text = alt?.trim().orEmpty()
    if (text.isEmpty()) return null
    val lower = text.lowercase()
    val generic = lower in setOf(
        "image", "img", "images", "picture", "photo", "figure", "pic", "illustration"
    ) || listOf(".jpg", ".jpeg", ".png", ".gif", ".webp", ".svg", ".bmp", ".avif")
        .any { lower.endsWith(it) }
    return if (generic) null else text
}

@Composable
fun ViewerScreen(
    book: IndexedBook,
    initialImageId: Int,
    onBackToScanner: () -> Unit,
    onOpenGallery: () -> Unit,
) {
    val context = LocalContext.current
    val resolver = context.contentResolver
    val images = remember(book) { book.manifest.images.sortedBy { it.id } }
    if (images.isEmpty()) {
        Box(Modifier.fillMaxSize().background(Color.Black), contentAlignment = Alignment.Center) {
            Text("No images in this book.", color = Color.White)
        }
        return
    }
    val initialPage = images.indexOfFirst { it.id == initialImageId }.coerceAtLeast(0)
    val pagerState = rememberPagerState(initialPage = initialPage, pageCount = { images.size })
    var hudVisible by remember { mutableStateOf(true) }

    val currentEntry = images[pagerState.currentPage]
    var zoom by remember(currentEntry.id) { mutableFloatStateOf(1f) }
    var pan by remember(currentEntry.id) { mutableStateOf(Offset.Zero) }
    val transformState = rememberTransformableState { zoomChange, panChange, _ ->
        zoom = (zoom * zoomChange).coerceIn(1f, 6f)
        if (zoom <= 1.05f) {
            pan = Offset.Zero
        } else {
            pan += panChange
        }
    }

    // Warm adjacent pages in the LRU while the user reads this one.
    LaunchedEffect(pagerState.currentPage, book.uri) {
        for (delta in listOf(-1, 1)) {
            val neighbor = images.getOrNull(pagerState.currentPage + delta) ?: continue
            ImageLoader.load(resolver, book.uri.toUri(), neighbor.file)
        }
    }

    Box(Modifier.fillMaxSize().background(Color.Black)) {
        HorizontalPager(
            state = pagerState,
            userScrollEnabled = zoom <= 1.05f,
            modifier = Modifier.fillMaxSize(),
        ) { page ->
            val entry = images[page]
            val bitmap by produceState<Bitmap?>(
                initialValue = null,
                key1 = book.uri,
                key2 = entry.id,
            ) {
                value = ImageLoader.load(resolver, book.uri.toUri(), entry.file)
            }
            val bmp = bitmap
            if (bmp != null) {
                // Zoom/pan/tap state is per displayed image; pages other
                // than current render at identity (transform applies to
                // the current page's image only via shared state when
                // it is current).
                val isCurrent = page == pagerState.currentPage
                Image(
                    bitmap = bmp.asImageBitmap(),
                    contentDescription = entry.alt ?: "IMG ${entry.id}",
                    contentScale = ContentScale.Fit,
                    modifier = Modifier
                        .fillMaxSize()
                        .then(
                            if (isCurrent) {
                                Modifier
                                    .pointerInput(entry.id) {
                                        detectTapGestures(
                                            onTap = { hudVisible = !hudVisible },
                                            onDoubleTap = {
                                                if (zoom > 1.05f) {
                                                    zoom = 1f
                                                    pan = Offset.Zero
                                                } else {
                                                    zoom = 2.5f
                                                }
                                            },
                                        )
                                    }
                                    .transformable(transformState)
                                    .graphicsLayer(
                                        scaleX = zoom,
                                        scaleY = zoom,
                                        translationX = pan.x,
                                        translationY = pan.y,
                                    )
                            } else {
                                Modifier
                            }
                        ),
                )
            } else {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    Text("Loading…", color = Color.White)
                }
            }
        }

        AnimatedVisibility(
            visible = hudVisible,
            modifier = Modifier.align(Alignment.TopCenter),
        ) {
            Surface(color = Color.Black.copy(alpha = 0.72f), modifier = Modifier.fillMaxWidth()) {
                Column(Modifier.statusBarsPadding().padding(horizontal = 16.dp, vertical = 10.dp)) {
                    Text(
                        book.title ?: book.fileName,
                        style = MaterialTheme.typography.titleMedium,
                        color = Color.White,
                    )
                    val chapterText = currentEntry.chapter
                    val pageText = currentEntry.page?.let { "p. $it" }
                    val subtitle = listOfNotNull(chapterText, pageText).joinToString(" · ")
                    Text(
                        buildString {
                            if (subtitle.isNotEmpty()) append("$subtitle · ")
                            append("IMG ${currentEntry.id} (${pagerState.currentPage + 1}/${images.size})")
                        },
                        style = MaterialTheme.typography.bodySmall,
                        color = Color(0xFFCCCCCC),
                    )
                }
            }
        }

        AnimatedVisibility(
            visible = hudVisible,
            modifier = Modifier.align(Alignment.BottomCenter),
        ) {
            Surface(color = Color.Black.copy(alpha = 0.72f), modifier = Modifier.fillMaxWidth()) {
                Column(Modifier.navigationBarsPadding().padding(horizontal = 16.dp, vertical = 10.dp)) {
                    val alt = meaningfulAlt(currentEntry.alt)
                    if (!alt.isNullOrEmpty()) {
                        Text(
                            alt,
                            style = MaterialTheme.typography.bodyMedium,
                            color = Color.White,
                        )
                        Spacer(Modifier.size(6.dp))
                    }
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        TextButton(onClick = onOpenGallery) { Text("Gallery") }
                        Spacer(Modifier.weight(1f))
                        TextButton(onClick = onBackToScanner) { Text("Scan") }
                    }
                }
            }
        }
    }
}
