package com.socialwars.nativehost

import android.content.Context
import android.media.AudioAttributes
import android.media.MediaPlayer
import android.media.SoundPool
import org.json.JSONObject
import java.io.File
import java.security.MessageDigest
import java.util.concurrent.Executors
import kotlin.math.min

/**
 * Original Social Wars audio assets.
 *
 * Short effects are decoded by SoundPool; longer background/battle tracks use MediaPlayer.
 * Source files are SHA-256 checked before being copied to app-private cache.
 */
internal class NativeAudioAssets(context: Context) : AutoCloseable {
    private val appContext = context.applicationContext
    private val executor = Executors.newSingleThreadExecutor()
    private val audioRoot = "socialwars/audio/"
    private val cacheRoot = File(appContext.cacheDir, "socialwars-audio").apply { mkdirs() }

    private val soundPool = SoundPool.Builder()
        .setMaxStreams(6)
        .setAudioAttributes(
            AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_GAME)
                .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                .build()
        )
        .build()

    private val records = loadManifest()
    private val soundIds = LinkedHashMap<String, Int>(40, 0.75f, true)
    private val maxLoadedShortSounds = 36
    private val namesBySoundId = HashMap<Int, String>()
    private val readySoundIds = HashSet<Int>()
    private val failedSoundIds = HashSet<Int>()
    private val pendingPlays = HashMap<String, Int>()
    private val loadingSoundNames = HashSet<String>()

    private var mediaPlayer: MediaPlayer? = null
    private var musicEnabled = false
    private var effectsEnabled = true
    private var effectsVolume = 0.85f
    private var musicVolume = 0.35f
    private var musicPreparing = false
    private var inForeground = true
    private var requestedMusic = "BACKGROUND.mp3"
    private var closed = false

    private val shortSounds = listOf(
        "click1.mp3", "clicck4.mp3", "construcc.mp3", "final.construc_1.mp3",
        "destroy_building.mp3", "explo1.mp3", "misil.mp3", "gunloop_1.mp3",
        "RobotShot1.mp3", "levelUP_1.mp3", "lumber.mp3", "gold.mp3",
        "metal.mp3", "curar_2.mp3", "collect.mp3", "100_enabled2.mp3",
        "101_imready.mp3", "102_recived.mp3", "antitank.mp3", "laserRobot.mp3",
        "103_dragonclick.mp3", "104_dragonMove.mp3", "105_dragondeath.mp3",
        "106_powerLaser.mp3", "107_laser4.mp3", "108_die-M.mp3", "109_die-W.mp3",
        "119_jetmove.mp3", "126_sword2.mp3", "127_swordOK.mp3"
    )

    init {
        soundPool.setOnLoadCompleteListener { pool, sampleId, status ->
            synchronized(this) {
                if (closed) {
                    failedSoundIds.remove(sampleId)
                    runCatching { pool.unload(sampleId) }
                    return@synchronized
                }
                if (status != 0) {
                    // The callback can race with loadShortSound() before the name is
                    // registered. Keep a one-shot failure marker for that ordering.
                    val name = namesBySoundId.remove(sampleId)
                    readySoundIds.remove(sampleId)
                    if (name == null) {
                        failedSoundIds.add(sampleId)
                    } else {
                        soundIds.remove(name)
                        pendingPlays.remove(name)
                    }
                    runCatching { pool.unload(sampleId) }
                    return@synchronized
                }
                failedSoundIds.remove(sampleId)
                readySoundIds.add(sampleId)
                val name = namesBySoundId[sampleId] ?: return@synchronized
                playPending(name, sampleId, pool)
                trimLoadedSounds(name)
            }
        }
        shortSounds.forEach { name -> requestShortSoundLoad(name) }
    }

    @Synchronized
    fun play(name: String) {
        if (closed || !effectsEnabled || name == "BACKGROUND.mp3" || name == "battle_1.mp3") return
        val sampleId = soundIds[name]
        if (sampleId == null) {
            if (records.containsKey(name)) {
                pendingPlays[name] = min(3, (pendingPlays[name] ?: 0) + 1)
                requestShortSoundLoad(name)
            }
            return
        }
        if (sampleId !in readySoundIds) {
            pendingPlays[name] = min(3, (pendingPlays[name] ?: 0) + 1)
            return
        }
        soundPool.play(sampleId, effectsVolume, effectsVolume, 1, 0, 1f)
    }

    @Synchronized
    fun setEffectsEnabled(enabled: Boolean) {
        if (closed) return
        effectsEnabled = enabled
        if (!enabled) pendingPlays.clear()
    }

    @Synchronized
    fun areEffectsEnabled(): Boolean = effectsEnabled && !closed

    @Synchronized
    fun setEffectsVolume(volume: Float) {
        if (closed) return
        effectsVolume = volume.coerceIn(0f, 1f)
    }

    @Synchronized
    fun currentEffectsVolume(): Float = effectsVolume

    @Synchronized
    fun setMusicVolume(volume: Float) {
        if (closed) return
        musicVolume = volume.coerceIn(0f, 1f)
        runCatching { mediaPlayer?.setVolume(musicVolume, musicVolume) }
    }

    @Synchronized
    fun currentMusicVolume(): Float = musicVolume


    @Synchronized
    fun toggleMusic(): Boolean {
        setMusicEnabled(!musicEnabled)
        return musicEnabled
    }

    @Synchronized
    fun setMusicEnabled(enabled: Boolean, battleTrack: Boolean = false) {
        if (closed) return
        musicEnabled = enabled
        if (!enabled) {
            mediaPlayer?.pause()
            return
        }
        val requested = if (battleTrack) "battle_1.mp3" else "BACKGROUND.mp3"
        if (requestedMusic != requested || mediaPlayer == null) {
            requestedMusic = requested
            prepareMusic(requested)
        } else if (inForeground && mediaPlayer?.isPlaying == false) {
            runCatching { mediaPlayer?.start() }
        }
    }

    @Synchronized
    fun pauseForBackground() {
        if (closed) return
        inForeground = false
        runCatching { mediaPlayer?.pause() }
    }

    @Synchronized
    fun resumeAfterForeground() {
        if (closed) return
        inForeground = true
        if (!musicEnabled) return
        val player = mediaPlayer
        if (player != null) {
            runCatching {
                if (!player.isPlaying) player.start()
            }
        } else {
            prepareMusic(requestedMusic)
        }
    }

    private fun loadManifest(): Map<String, AudioRecord> {
        val bytes = try {
            appContext.assets.open(audioRoot + "manifest.json").use { input ->
                val data = input.readBytes()
                if (data.isEmpty() || data.size > 256 * 1024) return emptyMap()
                data
            }
        } catch (_: Exception) {
            return emptyMap()
        }
        return try {
            val root = JSONObject(String(bytes, Charsets.UTF_8))
            if (root.optInt("schema_version", -1) != 1) return emptyMap()
            val files = root.optJSONArray("files") ?: return emptyMap()
            if (files.length() > 160) return emptyMap()
            val result = LinkedHashMap<String, AudioRecord>()
            for (index in 0 until files.length()) {
                val item = files.getJSONObject(index)
                val path = item.getString("path")
                val hash = item.getString("sha256")
                val size = item.optLong("bytes", -1L)
                if (!isSafeName(path) || !path.endsWith(".mp3") ||
                    size !in 1L..(4L * 1024L * 1024L) ||
                    !isSha256(hash) || result.containsKey(path)
                ) return emptyMap()
                result[path] = AudioRecord(hash, size)
            }
            result
        } catch (_: Exception) {
            emptyMap()
        }
    }

    @Synchronized
    private fun requestShortSoundLoad(name: String) {
        if (closed || !records.containsKey(name) || soundIds.containsKey(name) ||
            !loadingSoundNames.add(name)
        ) return
        try {
            executor.execute { loadShortSound(name) }
        } catch (_: Exception) {
            loadingSoundNames.remove(name)
        }
    }

    private fun loadShortSound(name: String) {
        val file = copyVerifiedAsset(name)
        val sampleId = if (file == null) 0 else runCatching {
            soundPool.load(file.absolutePath, 1)
        }.getOrDefault(0)
        synchronized(this) {
            loadingSoundNames.remove(name)
            if (closed) {
                if (sampleId != 0) runCatching { soundPool.unload(sampleId) }
                return
            }
            if (sampleId == 0) {
                pendingPlays.remove(name)
                return
            }
            if (failedSoundIds.remove(sampleId)) {
                pendingPlays.remove(name)
                runCatching { soundPool.unload(sampleId) }
                return
            }
            soundIds[name] = sampleId
            namesBySoundId[sampleId] = name
            if (sampleId in readySoundIds) {
                playPending(name, sampleId, soundPool)
                trimLoadedSounds(name)
            }
        }
    }

    /**
     * Keep a bounded LRU of decoded SoundPool samples. Assets remain in the APK and can be
     * verified/reloaded on demand after eviction, avoiding unbounded decoded-audio growth.
     * Do not evict samples whose asynchronous decode has not completed.
     */
    private fun trimLoadedSounds(protectedName: String) {
        while (soundIds.size > maxLoadedShortSounds) {
            val eldest = soundIds.entries.firstOrNull { entry ->
                entry.key != protectedName && entry.value in readySoundIds
            } ?: return
            soundIds.remove(eldest.key)
            namesBySoundId.remove(eldest.value)
            readySoundIds.remove(eldest.value)
            runCatching { soundPool.unload(eldest.value) }
        }
    }

    private fun playPending(name: String, sampleId: Int, pool: SoundPool) {
        val pending = pendingPlays.remove(name) ?: 0
        repeat(min(pending, 3)) {
            pool.play(sampleId, effectsVolume, effectsVolume, 1, 0, 1f)
        }
    }

    private fun prepareMusic(name: String) {
        if (musicPreparing || closed) return
        musicPreparing = true
        executor.execute {
            val file = copyVerifiedAsset(name)
            synchronized(this) {
                musicPreparing = false
                if (closed || !musicEnabled) return@synchronized
                if (requestedMusic != name) {
                    // The user changed the music mode while the previous track was loading.
                    prepareMusic(requestedMusic)
                    return@synchronized
                }
                if (file == null) return@synchronized
                runCatching {
                    mediaPlayer?.release()
                    mediaPlayer = MediaPlayer().apply {
                        setAudioAttributes(
                            AudioAttributes.Builder()
                                .setUsage(AudioAttributes.USAGE_GAME)
                                .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                                .build()
                        )
                        setDataSource(file.absolutePath)
                        isLooping = true
                        setVolume(musicVolume, musicVolume)
                        setOnPreparedListener { player ->
                            synchronized(this@NativeAudioAssets) {
                                if (!closed && inForeground && musicEnabled && requestedMusic == name) {
                                    player.start()
                                }
                            }
                        }
                        setOnErrorListener { player, _, _ ->
                            player.reset()
                            true
                        }
                        prepareAsync()
                    }
                }.onFailure {
                    mediaPlayer?.release()
                    mediaPlayer = null
                }
            }
        }
    }

    private fun copyVerifiedAsset(name: String): File? {
        val record = records[name] ?: return null
        val output = File(cacheRoot, name)
        if (output.isFile && output.length() == record.bytes) {
            val cachedHash = runCatching {
                sha256(output.readBytes())
            }.getOrNull()
            if (cachedHash == record.sha256) return output
        }

        val bytes = try {
            appContext.assets.open(audioRoot + name).use { input ->
                val data = input.readBytes()
                if (data.size.toLong() != record.bytes ||
                    data.size > 4 * 1024 * 1024 ||
                    sha256(data) != record.sha256
                ) return null
                data
            }
        } catch (_: Exception) {
            return null
        }
        return runCatching {
            output.parentFile?.mkdirs()
            output.writeBytes(bytes)
            output
        }.getOrNull()
    }

    private fun isSafeName(value: String): Boolean =
        value.isNotBlank() && value == File(value).name &&
            !value.contains("..") && !value.contains('\\')

    private fun isSha256(value: String): Boolean =
        value.length == 64 && value.all {
            it in '0'..'9' || it.lowercaseChar() in 'a'..'f'
        }

    private fun sha256(bytes: ByteArray): String =
        MessageDigest.getInstance("SHA-256").digest(bytes)
            .joinToString("") { "%02x".format(it) }

    @Synchronized
    override fun close() {
        if (closed) return
        closed = true
        musicEnabled = false
        mediaPlayer?.release()
        mediaPlayer = null
        soundPool.release()
        executor.shutdownNow()
        readySoundIds.clear()
        failedSoundIds.clear()
        soundIds.clear()
        namesBySoundId.clear()
        pendingPlays.clear()
        loadingSoundNames.clear()
    }

    private data class AudioRecord(val sha256: String, val bytes: Long)
}
