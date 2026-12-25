package com.xtc.imageviewer.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectTapGestures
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
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.xtc.imageviewer.data.ImageLoader
import com.xtc.imageviewer.data.IndexedBook

/** Pinch zoom with hard limits: never below 1x, never above 6x. */
internal fun pinchZoom(current: Float, zoomChange: Float): Float =
    (current * zoomChange).coerceIn(1f, 6f)

/**
 * Clamp pan so the zoomed image always covers the container: at most
 * half the overflow on each axis. At/below ~1x there is no pan.
 */
internal fun clampPanOffset(pan: Offset, zoom: Float, containerW: Int, containerH: Int): Offset {
    if (zoom <= 1.05f) return Offset.Zero
    val maxX = containerW * (zoom - 1f) / 2f
    val maxY = containerH * (zoom - 1f) / 2f
    return Offset(
        pan.x.coerceIn(-maxX, maxX),
        pan.y.coerceIn(-maxY, maxY),
    )
}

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
    var containerSize by remember { mutableStateOf(IntSize.Zero) }

    // Warm adjacent pages in the LRU while the user reads this one.
    LaunchedEffect(pagerState.currentPage, book.uri) {
        for (delta in listOf(-1, 1)) {
            val neighbor = images.getOrNull(pagerState.currentPage + delta) ?: continue
            ImageLoader.load(resolver, book, neighbor.file)
        }
    }

    Box(Modifier.fillMaxSize().background(Color.Black)) {
        HorizontalPager(
            state = pagerState,
            userScrollEnabled = zoom <= 1.05f,
            modifier = Modifier.fillMaxSize(),
        ) { page ->
            val entry = images[page]
            val image by rememberBookImage(book, entry.file)
            val bmp = (image as? BookImage.Ready)?.bitmap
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
                        .onSizeChanged { containerSize = it }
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
                                    // Custom pinch/pan: two fingers always
                                    // zoom (from 1x too); one finger pans
                                    // only while zoomed. At 1x a single-
                                    // finger drag is left UNCONSUMED so
                                    // the HorizontalPager gets the swipe.
                                    .pointerInput(entry.id) {
                                        awaitEachGesture {
                                            do {
                                                val event = awaitPointerEvent()
                                                val pressed =
                                                    event.changes.filter { it.pressed }
                                                when {
                                                    pressed.size >= 2 -> {
                                                        val zoomChange = event.calculateZoom()
                                                        val panChange = event.calculatePan()
                                                        if (zoomChange != 1f ||
                                                            panChange != Offset.Zero
                                                        ) {
                                                            zoom = pinchZoom(zoom, zoomChange)
                                                            pan = clampPanOffset(
                                                                pan + panChange,
                                                                zoom,
                                                                containerSize.width,
                                                                containerSize.height,
                                                            )
                                                            event.changes.forEach {
                                                                it.consume()
                                                            }
                                                        }
                                                    }
                                                    pressed.size == 1 && zoom > 1.05f -> {
                                                        val panChange = event.calculatePan()
                                                        if (panChange != Offset.Zero) {
                                                            pan = clampPanOffset(
                                                                pan + panChange,
                                                                zoom,
                                                                containerSize.width,
                                                                containerSize.height,
                                                            )
                                                            event.changes.forEach {
                                                                it.consume()
                                                            }
                                                        }
                                                    }
                                                    else -> Unit // leave for pager
                                                }
                                            } while (event.changes.any { it.pressed })
                                        }
                                    }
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
                Box(
                    Modifier
                        .fillMaxSize()
                        .pointerInput(Unit) {
                            detectTapGestures(onTap = { hudVisible = !hudVisible })
                        },
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        if (image is BookImage.Failed) {
                            "Couldn't load this image. The file may have been moved " +
                                "or changed — try Refresh in the Library."
                        } else {
                            "Loading…"
                        },
                        color = Color.White,
                        textAlign = TextAlign.Center,
                        modifier = Modifier.padding(24.dp),
                    )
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
