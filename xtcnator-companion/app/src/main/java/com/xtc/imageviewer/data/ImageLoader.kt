package com.xtc.imageviewer.data

import android.content.ContentResolver
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.RectF
import android.net.Uri
import android.os.Build
import android.util.LruCache
import androidx.annotation.RequiresApi
import com.caverock.androidsvg.SVG
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.ByteArrayInputStream
import java.io.Closeable
import java.nio.ByteBuffer

/** Includes size and mtime so a re-exported bundle is not served stale. */
internal fun imageCacheKey(uri: String, size: Long, lastModified: Long, file: String, maxDim: Int): String =
    "$uri:$size:$lastModified#$file@$maxDim"

/**
 * Decodes bundle images (JPEG/PNG/WebP/GIF/BMP via BitmapFactory /
 * ImageDecoder, SVG via androidsvg) with down-sampling and an LRU
 * memory cache. All heavy work runs on Dispatchers.IO.
 */
object ImageLoader {
    private const val MAX_ENTRY_BYTES: Long = 32L * 1024 * 1024

    private val cache: LruCache<String, Bitmap> = object : LruCache<String, Bitmap>(
        (Runtime.getRuntime().maxMemory() / 8).toInt().coerceAtLeast(4 * 1024 * 1024)
    ) {
        override fun sizeOf(key: String, value: Bitmap): Int = value.byteCount
    }

    /**
     * Load (and cache) the bitmap for one manifest image, sampled so
     * its longest side is at most `maxDim` px. Null when the image
     * cannot be read or decoded (file deleted, replaced, too large...).
     */
    suspend fun load(
        resolver: ContentResolver,
        book: IndexedBook,
        file: String,
        maxDim: Int = 2048,
    ): Bitmap? {
        val key = imageCacheKey(book.uri, book.size, book.lastModified, file, maxDim)
        cache.get(key)?.let { return it }
        val bitmap = withContext(Dispatchers.IO) {
            try {
                val source = SafLibrary.openSource(resolver, Uri.parse(book.uri))
                val bytes = try {
                    source.readEntry(file, MAX_ENTRY_BYTES)
                } finally {
                    (source as? Closeable)?.close()
                }
                bytes?.let { decodeBytes(it, file, maxDim) }?.let(::onWhite)
            } catch (e: Exception) {
                null
            } catch (e: OutOfMemoryError) {
                null
            }
        }
        if (bitmap != null) cache.put(key, bitmap)
        return bitmap
    }

    /** Book art assumes white paper: black line art would vanish on the black UI. */
    private fun onWhite(bitmap: Bitmap): Bitmap {
        if (!bitmap.hasAlpha()) return bitmap
        val out = Bitmap.createBitmap(bitmap.width, bitmap.height, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(out)
        canvas.drawColor(android.graphics.Color.WHITE)
        canvas.drawBitmap(bitmap, 0f, 0f, null)
        bitmap.recycle()
        return out
    }

    internal fun decodeBytes(bytes: ByteArray, fileName: String, maxDim: Int): Bitmap? {
        if (isSvg(bytes, fileName)) {
            return decodeSvg(bytes, maxDim)
        }
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            decodeWithImageDecoder(bytes, maxDim)
        } else {
            decodeWithBitmapFactory(bytes, maxDim)
        }
    }

    private fun isSvg(bytes: ByteArray, fileName: String): Boolean {
        if (fileName.endsWith(".svg", ignoreCase = true)) return true
        val head = bytes.take(512).toByteArray().decodeToString().trimStart()
        return head.startsWith("<") && head.contains("<svg", ignoreCase = true)
    }

    private fun decodeSvg(bytes: ByteArray, maxDim: Int): Bitmap? {
        return try {
            val svg = SVG.getFromInputStream(ByteArrayInputStream(bytes))
            val docW = svg.documentWidth.takeIf { it > 0f } ?: 1024f
            val docH = svg.documentHeight.takeIf { it > 0f } ?: 1024f
            val scale = minOf(
                maxDim.toFloat() / docW,
                maxDim.toFloat() / docH,
                1f,
            ).coerceAtLeast(0.01f)
            val w = (docW * scale).toInt().coerceAtLeast(1)
            val h = (docH * scale).toInt().coerceAtLeast(1)
            val bitmap = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
            val canvas = Canvas(bitmap)
            canvas.drawColor(android.graphics.Color.WHITE)
            svg.renderToCanvas(canvas, RectF(0f, 0f, w.toFloat(), h.toFloat()))
            bitmap
        } catch (e: Exception) {
            null
        }
    }

    @RequiresApi(Build.VERSION_CODES.P)
    private fun decodeWithImageDecoder(bytes: ByteArray, maxDim: Int): Bitmap? {
        return try {
            // The ByteArray overload of createSource only exists from API 31.
            val source = android.graphics.ImageDecoder.createSource(ByteBuffer.wrap(bytes))
            android.graphics.ImageDecoder.decodeBitmap(source) { decoder, info, _ ->
                val (sw, sh) = info.size.width to info.size.height
                val longest = maxOf(sw, sh)
                if (longest > maxDim) {
                    val f = maxDim.toFloat() / longest.toFloat()
                    decoder.setTargetSize(
                        (sw * f).toInt().coerceAtLeast(1),
                        (sh * f).toInt().coerceAtLeast(1),
                    )
                }
                decoder.allocator = android.graphics.ImageDecoder.ALLOCATOR_SOFTWARE
            }
        } catch (e: Exception) {
            decodeWithBitmapFactory(bytes, maxDim)
        }
    }

    private fun decodeWithBitmapFactory(bytes: ByteArray, maxDim: Int): Bitmap? {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
        val opts = BitmapFactory.Options().apply {
            inSampleSize = computeSampleSize(bounds.outWidth, bounds.outHeight, maxDim)
        }
        return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, opts)
    }

    internal fun computeSampleSize(width: Int, height: Int, maxDim: Int): Int {
        var sample = 1
        var w = width
        var h = height
        while (maxOf(w, h) > maxDim && sample < 64) {
            w /= 2
            h /= 2
            sample *= 2
        }
        return sample
    }
}
