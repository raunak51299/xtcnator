package com.xtc.imageviewer.data

import android.content.ContentResolver
import android.net.Uri
import android.provider.DocumentsContract
import java.io.FileInputStream

data class SafFileInfo(
    val uri: Uri,
    val name: String,
    val size: Long,
    val lastModified: Long,
)

/**
 * SAF (Storage Access Framework) access to the user's .xtcimg folder:
 * listing (tree root + one level of subfolders), document metadata,
 * and seekable-or-streaming bundle opens by content Uri.
 */
object SafLibrary {
    private val COLUMNS = arrayOf(
        DocumentsContract.Document.COLUMN_DOCUMENT_ID,
        DocumentsContract.Document.COLUMN_DISPLAY_NAME,
        DocumentsContract.Document.COLUMN_SIZE,
        DocumentsContract.Document.COLUMN_LAST_MODIFIED,
        DocumentsContract.Document.COLUMN_MIME_TYPE,
    )

    fun listXtcimgFiles(resolver: ContentResolver, treeUri: Uri): List<SafFileInfo> {
        val out = mutableListOf<SafFileInfo>()
        val rootDocId = DocumentsContract.getTreeDocumentId(treeUri)
        collectChildren(resolver, treeUri, rootDocId, out, depth = 0)
        return out.distinctBy { it.uri.toString() }
    }

    private fun collectChildren(
        resolver: ContentResolver,
        treeUri: Uri,
        parentDocId: String,
        out: MutableList<SafFileInfo>,
        depth: Int,
    ) {
        val childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, parentDocId)
        val subfolders = mutableListOf<String>()
        try {
            resolver.query(childrenUri, COLUMNS, null, null, null)?.use { cursor ->
            val idIdx = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_DOCUMENT_ID)
            val nameIdx = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_DISPLAY_NAME)
            val sizeIdx = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_SIZE)
            val modIdx = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_LAST_MODIFIED)
            val mimeIdx = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_MIME_TYPE)
            while (cursor.moveToNext()) {
                val docId = cursor.getString(idIdx) ?: continue
                val name = cursor.getString(nameIdx) ?: continue
                val mime = cursor.getString(mimeIdx)
                if (mime == DocumentsContract.Document.MIME_TYPE_DIR) {
                    if (depth == 0) subfolders.add(docId)
                    continue
                }
                if (!name.endsWith(".xtcimg", ignoreCase = true)) continue
                val docUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, docId)
                    out.add(
                        SafFileInfo(
                            uri = docUri,
                            name = name,
                            size = if (cursor.isNull(sizeIdx)) -1L else cursor.getLong(sizeIdx),
                            lastModified = if (cursor.isNull(modIdx)) 0L else cursor.getLong(modIdx),
                        )
                    )
                }
            }
        } catch (e: Exception) {
            // A provider hiccup on one folder must not kill the index.
        }
        if (depth == 0) {
            for (sub in subfolders) {
                collectChildren(resolver, treeUri, sub, out, depth = 1)
            }
        }
    }

    /** Display name/size/mtime for a single document Uri (picker or VIEW intent). */
    fun queryInfo(resolver: ContentResolver, uri: Uri): SafFileInfo? {
        // Document-style query first (works for tree document Uris).
        try {
            resolver.query(uri, COLUMNS, null, null, null)?.use { cursor ->
                if (cursor.moveToFirst()) {
                    val nameIdx = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_DISPLAY_NAME)
                    val sizeIdx = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_SIZE)
                    val modIdx = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_LAST_MODIFIED)
                    return SafFileInfo(
                        uri = uri,
                        name = cursor.getString(nameIdx) ?: "unknown.xtcimg",
                        size = if (cursor.isNull(sizeIdx)) -1L else cursor.getLong(sizeIdx),
                        lastModified = if (cursor.isNull(modIdx)) 0L else cursor.getLong(modIdx),
                    )
                }
            }
        } catch (e: Exception) {
            // Fall through to OpenableColumns.
        }
        return try {
            resolver.query(
                uri,
                arrayOf(
                    android.provider.OpenableColumns.DISPLAY_NAME,
                    android.provider.OpenableColumns.SIZE,
                ),
                null, null, null,
            )?.use { cursor ->
                if (!cursor.moveToFirst()) return null
                val nameIdx = cursor.getColumnIndexOrThrow(android.provider.OpenableColumns.DISPLAY_NAME)
                val sizeIdx = cursor.getColumnIndexOrThrow(android.provider.OpenableColumns.SIZE)
                SafFileInfo(
                    uri = uri,
                    name = cursor.getString(nameIdx) ?: "unknown.xtcimg",
                    size = if (cursor.isNull(sizeIdx)) -1L else cursor.getLong(sizeIdx),
                    lastModified = 0L,
                )
            }
        } catch (e: Exception) {
            null
        }
    }

    /**
     * Open a bundle by Uri: seekable FileChannel reader when the
     * provider gives a real file descriptor (the common SAF case),
     * streaming ZipInputStream reader otherwise.
     */
    fun openSource(resolver: ContentResolver, uri: Uri): XtcimgSource {
        val pfd = resolver.openFileDescriptor(uri, "r")
        if (pfd != null) {
            try {
                // Dup the descriptor so the channel owns its own fd;
                // closing the zip closes the dup, pfd closes the orig.
                val dup = pfd.dup()
                try {
                    val channel = FileInputStream(dup.fileDescriptor).channel
                    val zip = SeekableXtcimgZip(channel)
                    // Force central-directory parse now: non-seekable
                    // pipes fail here and fall back to streaming below.
                    zip.entries
                    pfd.close()
                    return zip
                } catch (e: Exception) {
                    runCatching { dup.close() }
                    throw e
                }
            } catch (e: Exception) {
                runCatching { pfd.close() }
                // fall through to streaming
            }
        }
        return StreamingXtcimgZip { resolver.openInputStream(uri)!! }
    }

    /** Parse manifest.json (max 8 MiB) from an opened bundle, or null. */
    fun readManifest(source: XtcimgSource): Manifest? {
        val bytes = source.readEntry("manifest.json", MAX_MANIFEST_BYTES) ?: return null
        return ManifestParser.parse(bytes)
    }

    const val MAX_MANIFEST_BYTES: Long = 8L * 1024 * 1024
}
