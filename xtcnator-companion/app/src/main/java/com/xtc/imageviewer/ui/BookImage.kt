package com.xtc.imageviewer.ui

import android.annotation.SuppressLint
import android.graphics.Bitmap
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.produceState
import androidx.compose.ui.platform.LocalContext
import com.xtc.imageviewer.data.ImageLoader
import com.xtc.imageviewer.data.IndexedBook

internal sealed interface BookImage {
    data object Loading : BookImage
    data object Failed : BookImage
    data class Ready(val bitmap: Bitmap) : BookImage
}

// Lint misses the assignment below (false positive).
@SuppressLint("ProduceStateDoesNotAssignValue")
@Composable
internal fun rememberBookImage(book: IndexedBook, file: String, maxDim: Int = 2048): State<BookImage> {
    val resolver = LocalContext.current.contentResolver
    return produceState<BookImage>(BookImage.Loading, book, file, maxDim) {
        value = BookImage.Loading
        val bitmap = ImageLoader.load(resolver, book, file, maxDim)
        value = if (bitmap == null) BookImage.Failed else BookImage.Ready(bitmap)
    }
}
