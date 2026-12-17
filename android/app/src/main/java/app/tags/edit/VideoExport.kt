package app.tags.edit

import android.content.ContentValues
import android.content.Context
import android.graphics.BitmapFactory
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.provider.MediaStore
import androidx.annotation.OptIn
import androidx.exifinterface.media.ExifInterface
import androidx.media3.common.C
import androidx.media3.common.Effect
import androidx.media3.common.MediaItem
import androidx.media3.common.MimeTypes
import androidx.media3.common.SpeedParameters
import androidx.media3.common.audio.AudioProcessor
import androidx.media3.common.audio.ChannelMixingAudioProcessor
import androidx.media3.common.audio.ChannelMixingMatrix
import androidx.media3.common.audio.SpeedProvider
import androidx.media3.common.util.ExperimentalApi
import androidx.media3.common.util.UnstableApi
import androidx.media3.effect.Presentation
import androidx.media3.effect.ScaleAndRotateTransformation
import androidx.media3.effect.SingleColorLut
import androidx.media3.transformer.Composition
import androidx.media3.transformer.EditedMediaItem
import androidx.media3.transformer.EditedMediaItemSequence
import androidx.media3.transformer.Effects
import androidx.media3.transformer.InAppMp4Muxer
import androidx.media3.container.Mp4LocationData
import androidx.media3.container.Mp4TimestampData
import androidx.media3.transformer.ExportException
import androidx.media3.transformer.ExportResult
import androidx.media3.transformer.ProgressHolder
import androidx.media3.transformer.Transformer
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import java.io.File
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

/** Saving a video edit with Media3 Transformer: H.264 and AAC in MP4, on the phone's own
 *  encoder. The originals are only read. */
@OptIn(UnstableApi::class, ExperimentalApi::class)
object VideoExport {
    /** What the editor needs to know about a clip's file: its shown size (after rotation),
     *  length and whether it has sound. */
    data class Probe(val width: Int, val height: Int, val duration: Double, val audio: Boolean)

    fun probe(ctx: Context, uri: Uri, video: Boolean): Probe {
        if (!video) {
            val o = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            ctx.contentResolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, o) }
            val turned = runCatching {
                ctx.contentResolver.openInputStream(uri)?.use { ExifInterface(it).rotationDegrees % 180 == 90 } ?: false
            }.getOrDefault(false)
            return if (turned) Probe(o.outHeight, o.outWidth, STILL_SECONDS, false) else Probe(o.outWidth, o.outHeight, STILL_SECONDS, false)
        }
        val m = MediaMetadataRetriever()
        try {
            m.setDataSource(ctx, uri)
            fun n(k: Int) = m.extractMetadata(k)?.toIntOrNull() ?: 0
            var w = n(MediaMetadataRetriever.METADATA_KEY_VIDEO_WIDTH); var h = n(MediaMetadataRetriever.METADATA_KEY_VIDEO_HEIGHT)
            if (n(MediaMetadataRetriever.METADATA_KEY_VIDEO_ROTATION) % 180 == 90) { val t = w; w = h; h = t }
            val ms = m.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)?.toLongOrNull() ?: 0
            val audio = m.extractMetadata(MediaMetadataRetriever.METADATA_KEY_HAS_AUDIO) == "yes"
            return Probe(w, h, ms / 1000.0, audio)
        } finally {
            m.release()
        }
    }

    private fun constant(speed: Float) = object : SpeedProvider {
        override fun getSpeed(timeUs: Long) = speed
        override fun getNextSpeedChangeTimeUs(timeUs: Long) = C.TIME_UNSET
    }

    /** Louder or quieter, for any channel count. */
    private fun volume(v: Float): AudioProcessor = ChannelMixingAudioProcessor().apply {
        for (n in 1..8) putChannelMixingMatrix(ChannelMixingMatrix.createForConstantGain(n, n).scaleBy(v))
    }

    /** Turn, frame and colour, the same for every clip (so they join at one size). */
    fun look(r: VRecipe, size: Pair<Int, Int>): List<Effect> = buildList {
        if (r.rotate % 4 != 0) add(ScaleAndRotateTransformation.Builder().setRotationDegrees(360f - 90f * (r.rotate % 4)).build())
        add(Presentation.createForWidthAndHeight(size.first, size.second, if (r.fit == "fit") Presentation.LAYOUT_SCALE_TO_FIT else Presentation.LAYOUT_SCALE_TO_FIT_WITH_CROP))
        lutCube(r)?.let { add(SingleColorLut.createFromCube(it)) }
    }

    fun mediaItem(c: VClip): MediaItem =
        if (c.video) {
            MediaItem.Builder().setUri(c.uri).setClippingConfiguration(
                MediaItem.ClippingConfiguration.Builder()
                    .setStartPositionMs((c.start * 1000).toLong())
                    .setEndPositionMs((c.end * 1000).toLong())
                    .build(),
            ).build()
        } else {
            MediaItem.Builder().setUri(c.uri).setImageDurationMs(((c.end - c.start) * 1000).toLong()).build()
        }

    /** Whether any clip is HDR (HLG or PQ), which needs tone-mapping to SDR. */
    fun hdr(ctx: Context, r: VRecipe): Boolean = r.clips.any { c ->
        c.video && runCatching {
            val m = MediaMetadataRetriever()
            try {
                m.setDataSource(ctx, Uri.parse(c.uri))
                val t = m.extractMetadata(MediaMetadataRetriever.METADATA_KEY_COLOR_TRANSFER)?.toIntOrNull()
                t == C.COLOR_TRANSFER_HLG || t == C.COLOR_TRANSFER_ST2084
            } finally {
                m.release()
            }
        }.getOrDefault(false)
    }

    /** Ways to bring HDR down to SDR, best first: the GPU (needs GL_EXT_YUV_target, which
     *  phones have and the emulator doesn't), the decoder (Android 12+, where the phone offers
     *  it), and last reading HDR as SDR (flatter colours, but it always works). */
    private val HDR_MODES = listOf(
        Composition.HDR_MODE_TONE_MAP_HDR_TO_SDR_USING_OPEN_GL,
        Composition.HDR_MODE_TONE_MAP_HDR_TO_SDR_USING_MEDIACODEC,
        Composition.HDR_MODE_EXPERIMENTAL_FORCE_INTERPRET_HDR_AS_SDR,
    )

    fun composition(r: VRecipe, size: Pair<Int, Int>, hdrMode: Int = HDR_MODES[0]): Composition {
        val shared = look(r, size)
        val items = r.clips.map { c ->
            val audio = mutableListOf<AudioProcessor>()
            val video = mutableListOf<Effect>()
            if (c.video && c.volume > 0 && c.volume != 1.0) audio += volume(c.volume.toFloat())
            video += shared
            EditedMediaItem.Builder(mediaItem(c))
                .setEffects(Effects(audio, video))
                .setRemoveAudio(r.mute || !c.video || c.volume <= 0)
                // Speed through the item, not an effect: it accounts for the trim's start.
                .apply { if (c.video && c.speed != 1.0) setSpeed(SpeedParameters(constant(c.speed.toFloat()), true)) }
                .apply { if (!c.video) setFrameRate(30) }
                .build()
        }
        val seq = EditedMediaItemSequence.Builder(items).experimentalSetForceAudioTrack(!r.mute).build()
        // HDR clips (HLG, PQ) come out SDR, as on the desktop: the looks are SDR colour, and
        // many phones can't encode HDR after effects.
        return Composition.Builder(seq).setHdrMode(hdrMode).build()
    }

    /** When and where, written into the file as the desktop does (creation time and ©xyz). */
    data class Stamp(val taken: Long?, val lat: Double?, val lon: Double?)

    /** Encode the edit into `out`; `progress` gets 0–100. Cancel the coroutine to stop. */
    suspend fun encode(ctx: Context, r: VRecipe, size: Pair<Int, Int>, out: File, stamp: Stamp, progress: (Int) -> Unit) {
        val modes = if (withContext(Dispatchers.IO) { hdr(ctx, r) }) HDR_MODES else HDR_MODES.take(1)
        for ((i, mode) in modes.withIndex()) {
            try {
                return encodeWith(ctx, r, size, out, stamp, mode, progress)
            } catch (e: ExportException) {
                if (i == modes.lastIndex) throw e
                android.util.Log.w("TagsVideo", "HDR mode $mode didn't work, trying the next: $e")
            }
        }
    }

    private suspend fun encodeWith(ctx: Context, r: VRecipe, size: Pair<Int, Int>, out: File, stamp: Stamp, hdrMode: Int, progress: (Int) -> Unit): Unit = withContext(Dispatchers.Main) {
        suspendCancellableCoroutine { cont ->
            val main = Handler(Looper.getMainLooper())
            val holder = ProgressHolder()
            var done = false
            val t = Transformer.Builder(ctx)
                .setVideoMimeType(MimeTypes.VIDEO_H264)
                .setAudioMimeType(MimeTypes.AUDIO_AAC)
                .setMuxerFactory(
                    InAppMp4Muxer.Factory { entries ->
                        stamp.taken?.takeIf { it > 0 }?.let {
                            val t = Mp4TimestampData.unixTimeToMp4TimeSeconds(it)
                            entries.removeAll { e -> e is Mp4TimestampData }
                            entries += Mp4TimestampData(t, t)
                        }
                        if (stamp.lat != null && stamp.lon != null) entries += Mp4LocationData(stamp.lat.toFloat(), stamp.lon.toFloat())
                    },
                )
                .addListener(object : Transformer.Listener {
                    override fun onCompleted(composition: Composition, result: ExportResult) {
                        done = true
                        if (cont.isActive) cont.resume(Unit)
                    }
                    override fun onError(composition: Composition, result: ExportResult, e: ExportException) {
                        done = true
                        if (cont.isActive) cont.resumeWithException(e)
                    }
                })
                .build()
            val poll = object : Runnable {
                override fun run() {
                    if (done) return
                    if (t.getProgress(holder) == Transformer.PROGRESS_STATE_AVAILABLE) progress(holder.progress)
                    main.postDelayed(this, 250)
                }
            }
            cont.invokeOnCancellation { main.post { if (!done) { done = true; t.cancel() } } }
            out.delete()
            t.start(composition(r, size, hdrMode), out.absolutePath)
            main.post(poll)
        }
    }

    /** Why a save failed, in words (Media3's messages name codecs and buffers). */
    fun why(e: Throwable): String {
        val x = generateSequence(e) { it.cause }.filterIsInstance<ExportException>().firstOrNull() ?: return e.message ?: e.javaClass.simpleName
        return when (x.errorCode) {
            ExportException.ERROR_CODE_DECODER_INIT_FAILED, ExportException.ERROR_CODE_DECODING_FAILED, ExportException.ERROR_CODE_DECODING_FORMAT_UNSUPPORTED ->
                "this phone can't decode one of the clips (its format, size or HDR is more than the phone's decoder handles)."
            ExportException.ERROR_CODE_ENCODER_INIT_FAILED, ExportException.ERROR_CODE_ENCODING_FAILED, ExportException.ERROR_CODE_ENCODING_FORMAT_UNSUPPORTED ->
                "this phone's video encoder refused this size. Try 1080p or 720p."
            ExportException.ERROR_CODE_IO_FILE_NOT_FOUND, ExportException.ERROR_CODE_IO_NO_PERMISSION -> "a clip can't be read any more (moved, deleted, or access was taken away)."
            ExportException.ERROR_CODE_MUXING_FAILED -> "writing the video failed. Is the phone's storage full?"
            else -> x.message ?: "the video couldn't be made (${x.errorCodeName})."
        }
    }

    /** "clip (edited) (2).mp4" → "clip": an edit of an edit is "clip (edited) (3).mp4", not
     *  "clip (edited) (2) (edited).mp4". */
    fun editedStem(name: String, fallback: String = "Video"): String =
        name.substringBeforeLast('.').replace(Regex("""( \(edited\)( \(\d+\))?)+$"""), "").trim().ifEmpty { fallback }

    data class Saved(val name: String, val uri: Uri, val beside: Boolean)

    /** Put the encoded file in the phone's videos: next to the first clip when Android allows
     *  (in DCIM or Movies), otherwise in Movies/Tags edits, with the first clip's date. */
    fun save(ctx: Context, first: Uri, file: File, known: Long? = null): Saved {
        val cr = ctx.contentResolver
        var name = "Video"; var folder = ""; var taken = 0L
        cr.query(first, arrayOf(MediaStore.MediaColumns.DISPLAY_NAME, MediaStore.MediaColumns.RELATIVE_PATH, MediaStore.MediaColumns.DATE_TAKEN), null, null, null)?.use { c ->
            if (c.moveToFirst()) {
                name = c.getString(0) ?: name
                folder = c.getString(1) ?: ""
                taken = c.getLong(2)
            }
        }
        if (taken <= 0) taken = known ?: 0
        val beside = folder.startsWith("DCIM/") || folder.startsWith("Movies/")
        val values = ContentValues().apply {
            put(MediaStore.MediaColumns.DISPLAY_NAME, "${editedStem(name)} (edited).mp4")
            put(MediaStore.MediaColumns.MIME_TYPE, "video/mp4")
            put(MediaStore.MediaColumns.RELATIVE_PATH, if (beside) folder else "Movies/Tags edits/")
            if (taken > 0) put(MediaStore.MediaColumns.DATE_TAKEN, taken)
            put(MediaStore.MediaColumns.IS_PENDING, 1)
        }
        val dst = cr.insert(MediaStore.Video.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY), values) ?: error("Android didn't let Tags create the file.")
        try {
            cr.openOutputStream(dst)!!.use { o -> file.inputStream().use { it.copyTo(o) } }
            cr.update(dst, ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }, null, null)
        } catch (e: Exception) {
            runCatching { cr.delete(dst, null, null) }
            throw e
        }
        var final = values.getAsString(MediaStore.MediaColumns.DISPLAY_NAME)
        cr.query(dst, arrayOf(MediaStore.MediaColumns.DISPLAY_NAME), null, null, null)?.use { c -> if (c.moveToFirst()) final = c.getString(0) ?: final }
        return Saved(final, dst, beside)
    }
}
