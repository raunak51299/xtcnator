package com.xtc.imageviewer.data

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

/**
 * `.xtcimg` bundle manifest, wire-compatible with xtc-converter's
 * sidecar writer. Unknown JSON fields are ignored (forward compat);
 * author/chapter/alt/page are optional.
 */
@Serializable
data class Manifest(
    val version: Int = 1,
    val book_id: String,
    val title: String? = null,
    val author: String? = null,
    val images: List<ManifestImage> = emptyList(),
)

@Serializable
data class ManifestImage(
    val id: Int,
    val file: String,
    val page: Int? = null,
    val chapter: String? = null,
    val alt: String? = null,
)

object ManifestParser {
    private val json = Json {
        ignoreUnknownKeys = true
        isLenient = true
    }
    private val BOOK_ID = Regex("^\\d{6}$")

    /**
     * A manifest entry path is safe to resolve inside the bundle only
     * when it is a plain relative archive path: no `..` segments, no
     * leading `/`, no backslashes, not blank.
     */
    fun isSafeArchivePath(file: String): Boolean {
        if (file.isBlank()) return false
        if (file.contains('\\')) return false
        if (file.startsWith("/")) return false
        return file.split('/').none { it == ".." }
    }

    /**
     * Parse + validate. Throws IllegalArgumentException on a malformed
     * book id, unsupported version, or any unsafe image path.
     */
    fun parse(bytes: ByteArray): Manifest {
        val manifest = json.decodeFromString<Manifest>(bytes.decodeToString())
        require(manifest.version == 1) { "unsupported manifest version ${manifest.version}" }
        require(BOOK_ID.matches(manifest.book_id)) {
            "invalid book_id '${manifest.book_id}' (expected 6 digits)"
        }
        for (image in manifest.images) {
            require(isSafeArchivePath(image.file)) {
                "unsafe image path in manifest: '${image.file}'"
            }
            require(image.id in 1..9999) { "invalid image id ${image.id}" }
        }
        return manifest
    }
}
