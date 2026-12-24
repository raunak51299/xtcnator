package com.xtc.imageviewer

import com.xtc.imageviewer.data.SeekableXtcimgZip
import com.xtc.imageviewer.data.StreamingXtcimgZip
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.io.FileOutputStream
import java.util.zip.CRC32
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream

class XtcimgZipTest {
    private val manifestJson =
        """{"version":1,"book_id":"482910","title":"T","images":[{"id":1,"file":"img/0001.jpg"}]}"""
            .encodeToByteArray()
    private val imageBytes = byteArrayOf(0xFF.toByte(), 0xD8.toByte(), 1, 2, 3, 4, 5)
    private val deflatedBytes = "hello deflated world".repeat(50).encodeToByteArray()

    private fun writeBundle(): File {
        val file = File.createTempFile("bundle", ".xtcimg")
        ZipOutputStream(FileOutputStream(file)).use { zip ->
            // manifest.json STORED (like the converter writes).
            zip.putNextEntry(storedEntry("manifest.json", manifestJson))
            zip.write(manifestJson)
            zip.closeEntry()
            // img/0001.jpg STORED verbatim bytes.
            zip.putNextEntry(storedEntry("img/0001.jpg", imageBytes))
            zip.write(imageBytes)
            zip.closeEntry()
            // img/0002.png DEFLATED (robustness for other producers).
            zip.putNextEntry(ZipEntry("img/0002.png"))
            zip.write(deflatedBytes)
            zip.closeEntry()
        }
        return file
    }

    private fun storedEntry(name: String, data: ByteArray): ZipEntry {
        val entry = ZipEntry(name)
        entry.method = ZipEntry.STORED
        entry.size = data.size.toLong()
        val crc = CRC32()
        crc.update(data)
        entry.crc = crc.value
        return entry
    }

    @Test
    fun seekableReaderReadsManifestAndEntries() {
        val file = writeBundle()
        SeekableXtcimgZip.open(file).use { zip ->
            val names = zip.entryNames()
            assertTrue(names.containsAll(listOf("manifest.json", "img/0001.jpg", "img/0002.png")))
            assertArrayEquals(manifestJson, zip.readEntry("manifest.json"))
            assertArrayEquals(imageBytes, zip.readEntry("img/0001.jpg"))
            assertArrayEquals(deflatedBytes, zip.readEntry("img/0002.png"))
            assertNull(zip.readEntry("img/missing.jpg"))
        }
    }

    @Test
    fun seekableReaderEnforcesMaxBytes() {
        val file = writeBundle()
        SeekableXtcimgZip.open(file).use { zip ->
            assertThrows(com.xtc.imageviewer.data.XtcimgZipException::class.java) {
                zip.readEntry("img/0002.png", maxBytes = 8)
            }
        }
    }

    @Test
    fun streamingReaderFallsBackCleanly() {
        val file = writeBundle()
        val zip = StreamingXtcimgZip { file.inputStream() }
        assertTrue(zip.entryNames().contains("img/0001.jpg"))
        assertArrayEquals(imageBytes, zip.readEntry("img/0001.jpg"))
        assertArrayEquals(deflatedBytes, zip.readEntry("img/0002.png"))
        assertNull(zip.readEntry("nope.jpg"))
    }
}
