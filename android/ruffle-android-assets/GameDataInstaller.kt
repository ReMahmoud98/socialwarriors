package rs.ruffle

import android.content.Context
import java.io.BufferedInputStream
import java.io.BufferedOutputStream
import java.io.File
import java.io.FileOutputStream
import java.security.MessageDigest
import org.json.JSONObject
import java.text.Normalizer
import java.util.Locale
import java.util.zip.ZipInputStream
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * Installs the bundled Social Wars data archive into app-private storage.
 * This is platform file handling only; game state and rules remain in Rust.
 */
object GameDataInstaller {
    private const val ARCHIVE_NAME = "socialwars-data.zip"
    private const val DATA_VERSION = "socialwars-1.5.4-data-v2"
    private const val MAX_UNCOMPRESSED_BYTES = 600L * 1024L * 1024L
    private const val MAX_ENTRY_BYTES = 300L * 1024L * 1024L
    private const val MAX_ENTRIES = 100_000
    private const val MAX_PATH_LENGTH = 4_096
    private const val MAX_PATH_DEPTH = 64
    private const val BUFFER_SIZE = 64 * 1024

    private val requiredFiles = setOf(
        "offline_data_manifest.json",
        "config/main.json",
        "assets/flash/SWLoader.swf",
        "assets/flash/Basesec_1.5.4.swf",
    )

    private fun isCurrentInstall(directory: File): Boolean {
        if (!directory.isDirectory) return false
        val marker = File(directory, ".installed")
        val markerMatches = runCatching { marker.isFile && marker.readText() == "$DATA_VERSION\n" }
            .getOrDefault(false)
        return markerMatches && requiredFiles.all { relative ->
            val file = File(directory, relative)
            file.isFile && file.length() > 0L
        }
    }

    suspend fun ensureInstalled(context: Context): File = withContext(Dispatchers.IO) {
        val root = File(context.filesDir, "socialwars")
        val installed = File(root, "game-data")
        if (isCurrentInstall(installed)) return@withContext installed

        if (!root.exists() && !root.mkdirs()) {
            error("Could not create Social Wars app data directory")
        }
        require(root.isDirectory) { "Social Wars app data path is not a directory" }

        val staging = File(root, "game-data.installing")
        val backup = File(root, "game-data.previous")
        if (staging.exists() && !staging.deleteRecursively()) {
            error("Could not clear the incomplete Social Wars installation")
        }

        // Recover a committed backup even when a failed swap left an invalid target directory.
        // Never discard a valid backup merely because a partial target still exists.
        if (backup.exists() && isCurrentInstall(backup) && !isCurrentInstall(installed)) {
            if (installed.exists() && !installed.deleteRecursively()) {
                error("Could not remove the incomplete installation before recovery")
            }
            if (!backup.renameTo(installed)) {
                error("Could not recover the previous Social Wars data installation")
            }
        } else if (!installed.exists() && backup.exists() && !backup.renameTo(installed)) {
            error("Could not recover the previous Social Wars data installation")
        }
        if (isCurrentInstall(installed)) return@withContext installed
        if (!staging.mkdirs()) error("Could not create temporary game data directory")

        var totalBytes = 0L
        var entryCount = 0
        val seenPaths = HashSet<String>()
        val foundRequiredFiles = HashSet<String>()
        try {
            context.assets.open(ARCHIVE_NAME).use { raw ->
                ZipInputStream(BufferedInputStream(raw, BUFFER_SIZE)).use { zip ->
                    val buffer = ByteArray(BUFFER_SIZE)
                    while (true) {
                        val entry = zip.nextEntry ?: break
                        val rawName = entry.name
                        entryCount += 1
                        require(entryCount <= MAX_ENTRIES) {
                            "Social Wars archive contains too many entries"
                        }
                        require(rawName.isNotBlank() && rawName.length <= MAX_PATH_LENGTH) {
                            "Archive contains an empty or excessively long path"
                        }
                        require(!rawName.startsWith('/') && !rawName.contains('\\') &&
                            !rawName.contains('\u0000')) {
                            "Archive contains an invalid path"
                        }

                        val components = rawName.trimEnd('/').split('/')
                        require(components.size in 1..MAX_PATH_DEPTH && components.all { part ->
                            part.isNotEmpty() && part != "." && part != ".." && !part.contains(':')
                        }) { "Archive contains an invalid path component" }

                        // NFC + case-folding prevents visually/effectively duplicate paths.
                        val normalizedPath = components.joinToString("/") {
                            Normalizer.normalize(it, Normalizer.Form.NFC)
                        }
                        val collisionKey = normalizedPath.lowercase(Locale.ROOT)
                        require(seenPaths.add(collisionKey)) {
                            "Archive contains a duplicate or case-colliding path: $rawName"
                        }

                        val target = File(staging, normalizedPath)
                        val stagingPrefix = staging.canonicalPath + File.separator
                        require(target.canonicalPath.startsWith(stagingPrefix)) {
                            "Archive path escapes the installation directory"
                        }

                        if (entry.isDirectory) {
                            require(!target.exists() || target.isDirectory) {
                                "Archive path conflicts with an existing file: $rawName"
                            }
                            if (!target.exists() && !target.mkdirs()) {
                                error("Could not create game data folder: $rawName")
                            }
                        } else {
                            require(!target.exists()) {
                                "Archive path conflicts with an existing entry: $rawName"
                            }
                            val parent = target.parentFile
                                ?: error("Archive entry has no parent directory")
                            if (!parent.exists() && !parent.mkdirs()) {
                                error("Could not create game data folder for: $rawName")
                            }

                            var entryBytes = 0L
                            BufferedOutputStream(FileOutputStream(target), BUFFER_SIZE).use { output ->
                                while (true) {
                                    val count = zip.read(buffer)
                                    if (count < 0) break
                                    if (count == 0) continue
                                    entryBytes += count
                                    totalBytes += count
                                    require(entryBytes <= MAX_ENTRY_BYTES) {
                                        "Social Wars archive entry exceeds its size limit: $rawName"
                                    }
                                    require(totalBytes <= MAX_UNCOMPRESSED_BYTES) {
                                        "Social Wars data archive exceeds its size limit"
                                    }
                                    output.write(buffer, 0, count)
                                }
                                output.flush()
                            }
                            if (normalizedPath in requiredFiles) foundRequiredFiles.add(normalizedPath)
                        }
                        zip.closeEntry()
                    }
                }
            }

            require(foundRequiredFiles.containsAll(requiredFiles)) {
                "Social Wars archive is incomplete; required game files are missing"
            }

            // Verify every extracted payload file against the packager's manifest.
            // This catches truncated or substituted assets before the install is committed.
            val manifestFile = File(staging, "offline_data_manifest.json")
            val manifest = JSONObject(manifestFile.readText(Charsets.UTF_8))
            require(manifest.optInt("format", -1) == 2) {
                "Unsupported Social Wars data manifest version"
            }
            val manifestFiles = manifest.optJSONArray("files")
                ?: error("Social Wars data manifest has no file list")
            require(manifestFiles.length() == entryCount - 1) {
                "Social Wars data manifest entry count does not match the archive"
            }
            val manifestPaths = HashSet<String>()
            for (index in 0 until manifestFiles.length()) {
                val item = manifestFiles.getJSONObject(index)
                val relative = item.getString("path")
                require(relative.isNotBlank() && !relative.startsWith('/') &&
                    !relative.contains('\\') && !relative.contains('\u0000')) {
                    "Invalid path in Social Wars data manifest"
                }
                val parts = relative.split('/')
                require(parts.all { it.isNotEmpty() && it != "." && it != ".." && !it.contains(':') }) {
                    "Invalid path component in Social Wars data manifest"
                }
                val normalized = parts.joinToString("/") {
                    Normalizer.normalize(it, Normalizer.Form.NFC)
                }
                require(manifestPaths.add(normalized.lowercase(Locale.ROOT))) {
                    "Duplicate path in Social Wars data manifest"
                }
                val file = File(staging, normalized)
                require(file.isFile && file.length() == item.getLong("size")) {
                    "Missing or truncated Social Wars asset: $relative"
                }
                val expectedHash = item.getString("sha256")
                require(expectedHash.matches(Regex("[0-9a-f]{64}"))) {
                    "Invalid SHA-256 in Social Wars data manifest"
                }
                val digest = MessageDigest.getInstance("SHA-256")
                file.inputStream().buffered(BUFFER_SIZE).use { input ->
                    val buffer = ByteArray(BUFFER_SIZE)
                    while (true) {
                        val count = input.read(buffer)
                        if (count < 0) break
                        if (count > 0) digest.update(buffer, 0, count)
                    }
                }
                val actualHash = digest.digest().joinToString("") { "%02x".format(it.toInt() and 0xff) }
                require(actualHash == expectedHash) {
                    "SHA-256 mismatch for Social Wars asset: $relative"
                }
            }
            require(manifestPaths.size == entryCount - 1) {
                "Social Wars archive contains files missing from its manifest"
            }

            FileOutputStream(File(staging, ".installed")).use { marker ->
                marker.write("$DATA_VERSION\n".toByteArray(Charsets.UTF_8))
                marker.fd.sync()
            }

            // At this point any current-version backup has already been restored above.
            // A stale backup can be removed before preserving the current target.
            if (backup.exists() && !backup.deleteRecursively()) {
                error("Could not clear the obsolete Social Wars backup")
            }
            if (installed.exists() && !installed.renameTo(backup)) {
                error("Could not preserve the previous Social Wars data installation")
            }
            if (!staging.renameTo(installed)) {
                val restored = !backup.exists() || backup.renameTo(installed)
                if (!restored) {
                    error("Could not finalize installation or restore the previous data")
                }
                error("Could not finalize Social Wars data installation; previous data restored")
            }
            if (backup.exists() && !backup.deleteRecursively()) {
                // The new install is valid; a leftover backup is safe and recoverable.
            }
            installed
        } catch (failure: Throwable) {
            staging.deleteRecursively()
            throw failure
        }
    }
}
