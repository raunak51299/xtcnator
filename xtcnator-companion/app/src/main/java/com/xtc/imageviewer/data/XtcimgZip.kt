package com.xtc.imageviewer.data

import java.io.ByteArrayOutputStream
import java.io.Closeable
import java.io.File
import java.io.InputStream
import java.nio.ByteBuffer
import java.nio.channels.FileChannel
import java.util.zip.Inflater
import java.util.zip.InflaterInputStream
import java.util.zip.ZipInputStream

class XtcimgZipException(message: String) : Exception(message)

data class ZipEntryInfo(
    val name: String,
    val method: Int,
    val compressedSize: Long,
    val size: Long,
    val localHeaderOffset: Long,
)

/** Random-access reads from a `.xtcimg` bundle without extracting it. */
interface XtcimgSource {
    fun entryNames(): List<String>

    /**
     * Decompressed bytes of `name`, or null when absent. Throws
     * [XtcimgZipException] when the entry exceeds [maxBytes] or uses an
     * unsupported compression method.
     */
    fun readEntry(name: String, maxBytes: Long = DEFAULT_MAX_ENTRY_BYTES): ByteArray?

    companion object {
        const val DEFAULT_MAX_ENTRY_BYTES: Long = 32L * 1024 * 1024
    }
}

/**
 * Seekable ZIP reader over a [FileChannel]: parses the central
 * directory once, then reads entries by seeking straight to their
 * local headers (O(1) per entry, no full-archive scan). Supports
 * STORED (how xtc-converter writes .xtcimg) and DEFLATED entries.
 */
class SeekableXtcimgZip(
    private val channel: FileChannel,
    private val closeChannel: Boolean = true,
    /** What [close] releases; pass the object owning the file descriptor. */
    private val owner: Closeable = channel,
) : XtcimgSource, Closeable {

    val entries: List<ZipEntryInfo> by lazy { parseCentralDirectory() }

    override fun entryNames(): List<String> = entries.map { it.name }

    override fun readEntry(name: String, maxBytes: Long): ByteArray? {
        val entry = entries.firstOrNull { it.name == name } ?: return null
        if (entry.size > maxBytes) {
            throw XtcimgZipException("entry '$name' is ${entry.size} bytes (max $maxBytes)")
        }
        val local = ByteArray(30)
        readFullyAt(entry.localHeaderOffset, local)
        val sig = u32le(local, 0)
        if (sig != 0x04034b50L) throw XtcimgZipException("bad local header for '$name'")
        val nameLen = u16le(local, 26).toLong()
        val extraLen = u16le(local, 28).toLong()
        val dataPos = entry.localHeaderOffset + 30 + nameLen + extraLen
        val compressed = ByteArray(entry.compressedSize.toInt())
        readFullyAt(dataPos, compressed)
        return when (entry.method) {
            0 -> compressed
            8 -> inflate(compressed, entry.size, maxBytes, name)
            else -> throw XtcimgZipException(
                "unsupported compression method ${entry.method} for '$name'"
            )
        }
    }

    override fun close() {
        if (closeChannel) owner.close()
    }

    private fun inflate(compressed: ByteArray, expectedSize: Long, maxBytes: Long, name: String): ByteArray {
        val inflater = Inflater(true)
        val out = ByteArrayOutputStream(minOf(expectedSize, maxBytes).toInt().coerceAtLeast(0))
        InflaterInputStream(compressed.inputStream(), inflater).use { input ->
            val buf = ByteArray(8192)
            var total = 0L
            while (true) {
                val n = input.read(buf)
                if (n < 0) break
                total += n
                if (total > maxBytes) {
                    throw XtcimgZipException("entry '$name' decompresses beyond $maxBytes bytes")
                }
                out.write(buf, 0, n)
            }
        }
        return out.toByteArray()
    }

    private fun parseCentralDirectory(): List<ZipEntryInfo> {
        val size = channel.size()
        if (size < 22) throw XtcimgZipException("file too small to be a ZIP archive ($size bytes)")
        val tailLen = minOf(size, 65_536L + 22)
        val tail = ByteBuffer.allocate(tailLen.toInt())
        readFullyAt(size - tailLen, tail.array())
        var eocd = -1
        var i = tailLen.toInt() - 22
        while (i >= 0) {
            if (u32le(tail.array(), i) == 0x06054b50L) {
                eocd = i
                break
            }
            i--
        }
        if (eocd < 0) throw XtcimgZipException("end of central directory not found")
        val totalEntries = u16le(tail.array(), eocd + 10)
        val cdSize = u32le(tail.array(), eocd + 12)
        val cdOffset = u32le(tail.array(), eocd + 16)
        if (cdSize > MAX_CENTRAL_DIRECTORY_BYTES) {
            throw XtcimgZipException("central directory too large ($cdSize bytes)")
        }
        if (cdOffset + cdSize > size) throw XtcimgZipException("central directory out of bounds")
        val cd = ByteArray(cdSize.toInt())
        readFullyAt(cdOffset, cd)

        val out = ArrayList<ZipEntryInfo>(totalEntries)
        var p = 0
        while (p + 46 <= cd.size) {
            if (u32le(cd, p) != 0x02014b50L) break
            val method = u16le(cd, p + 10)
            val compSize = u32le(cd, p + 20)
            val uncompSize = u32le(cd, p + 24)
            val nameLen = u16le(cd, p + 28)
            val extraLen = u16le(cd, p + 30)
            val commentLen = u16le(cd, p + 32)
            val localOffset = u32le(cd, p + 42)
            if (compSize == 0xFFFF_FFFFL || uncompSize == 0xFFFF_FFFFL || localOffset == 0xFFFF_FFFFL) {
                throw XtcimgZipException("ZIP64 entries are not supported")
            }
            val nameStart = p + 46
            val nameEnd = nameStart + nameLen
            if (nameEnd > cd.size) throw XtcimgZipException("truncated central directory")
            val name = cd.decodeToString(nameStart, nameEnd)
            out.add(ZipEntryInfo(name, method, compSize, uncompSize, localOffset))
            p = nameEnd + extraLen + commentLen
        }
        return out
    }

    private fun readFullyAt(position: Long, buf: ByteArray) {
        val bb = ByteBuffer.wrap(buf)
        var pos = position
        while (bb.hasRemaining()) {
            val n = channel.read(bb, pos)
            if (n < 0) throw XtcimgZipException("unexpected end of archive at $pos")
            pos += n
        }
    }

    companion object {
        private const val MAX_CENTRAL_DIRECTORY_BYTES: Long = 16L * 1024 * 1024

        fun open(file: File): SeekableXtcimgZip {
            val channel = file.inputStream().channel
            return SeekableXtcimgZip(channel)
        }
    }
}

/**
 * Fallback for non-seekable storage providers: each read re-opens the
 * stream and scans entries with [ZipInputStream] until the named entry.
 * Correct for any provider, slower for repeated reads — used only when
 * a seekable channel cannot be obtained from the SAF descriptor.
 */
class StreamingXtcimgZip(
    private val openStream: () -> InputStream,
) : XtcimgSource {

    override fun entryNames(): List<String> {
        val names = mutableListOf<String>()
        openStream().use { input ->
            val zip = ZipInputStream(input)
            var entry = zip.nextEntry
            while (entry != null) {
                names.add(entry.name)
                entry = zip.nextEntry
            }
        }
        return names
    }

    override fun readEntry(name: String, maxBytes: Long): ByteArray? {
        openStream().use { input ->
            val zip = ZipInputStream(input)
            var entry = zip.nextEntry
            while (entry != null) {
                if (entry.name == name) {
                    val out = ByteArrayOutputStream()
                    val buf = ByteArray(8192)
                    var total = 0L
                    while (true) {
                        val n = zip.read(buf)
                        if (n < 0) break
                        total += n
                        if (total > maxBytes) {
                            throw XtcimgZipException("entry '$name' exceeds $maxBytes bytes")
                        }
                        out.write(buf, 0, n)
                    }
                    return out.toByteArray()
                }
                entry = zip.nextEntry
            }
        }
        return null
    }
}

private fun u16le(bytes: ByteArray, off: Int): Int =
    (bytes[off].toInt() and 0xFF) or ((bytes[off + 1].toInt() and 0xFF) shl 8)

private fun u32le(bytes: ByteArray, off: Int): Long =
    (bytes[off].toLong() and 0xFF) or
        ((bytes[off + 1].toLong() and 0xFF) shl 8) or
        ((bytes[off + 2].toLong() and 0xFF) shl 16) or
        ((bytes[off + 3].toLong() and 0xFF) shl 24)
