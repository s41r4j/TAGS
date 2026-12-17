package app.tags

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.util.Log
import app.tags.edit.FILTERS
import app.tags.edit.Recipe
import app.tags.edit.STILL_SECONDS
import app.tags.edit.Session
import app.tags.edit.VClip
import app.tags.edit.VRecipe
import app.tags.edit.VideoExport
import app.tags.edit.autoAdjust
import app.tags.edit.fitAspect
import app.tags.edit.frameSize
import app.tags.edit.turn
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

/**
 * Debug builds only: runs the editors the way their screens do, for scripts/android_check.py.
 *
 * `adb shell am broadcast -a app.tags.DEBUG_EDIT --es photo <content uri>` applies Auto, a
 * quarter turn, a square crop and the Warm filter, and saves.
 * `... --es video <uri>[,<uri>…] [--es filter vintage] [--es aspect 9:16] [--ef speed 2]` makes a
 * video of those items (each video whole, each photo for 3 s), the speed on the videos.
 * `... --es recipe64 <base64 of a recipe's JSON, clips by "uri">` renders that recipe into the
 * app's files (files/debug-recipe.mp4, for scripts/video_checks.py to pull) without saving it to
 * the phone's videos; it logs `edit recipe -> <path> WxH <length>`.
 * Each logs (tag TagsCheck) `edit photo -> <saved name>` or `edit video -> <saved name>`, or
 * `edit failed: <why>`.
 */
class DebugEdit : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val ctx = context.applicationContext
        val photo = intent.getStringExtra("photo")
        val video = intent.getStringExtra("video")
        val filter = intent.getStringExtra("filter") ?: "vintage"
        val aspect = intent.getStringExtra("aspect") ?: "9:16"
        val speed = intent.getFloatExtra("speed", 1f).toDouble()
        val recipe = intent.getStringExtra("recipe64")?.let { String(android.util.Base64.decode(it, android.util.Base64.DEFAULT)) }
        CoroutineScope(Dispatchers.Default).launch {
            try {
                if (recipe != null) {
                    val r = VRecipe.fromJson(recipe)
                    val first = VideoExport.probe(ctx, Uri.parse(r.clips[0].uri), r.clips[0].video)
                    val size = frameSize(r, first.width, first.height)
                    val out = File(ctx.filesDir, "debug-recipe.mp4")
                    val t0 = System.currentTimeMillis()
                    VideoExport.encode(ctx, r, size, out, VideoExport.Stamp(null, null, null)) {}
                    Log.i("TagsCheck", "edit recipe -> ${out.absolutePath} ${size.first}x${size.second} ${"%.3f".format(r.length)} ${System.currentTimeMillis() - t0}ms")
                }
                if (photo != null) {
                    val s = Session.open(ctx, Uri.parse(photo))
                    val full = s.bases[0].full
                    var r = Recipe(adj = autoAdjust(full), filter = if ("warm" in FILTERS) "warm" else "none")
                    r = turn(r, 1)
                    r = r.copy(crop = fitAspect(r, full.width, full.height, 1f))
                    s.commit(r)
                    val saved = s.save(ctx)
                    Log.i("TagsCheck", "edit photo -> ${saved.name}")
                }
                if (video != null) {
                    val clips = video.split(',').map { u ->
                        val uri = Uri.parse(u)
                        val isVideo = u.contains("/video/")
                        val p = VideoExport.probe(ctx, uri, isVideo)
                        if (isVideo) VClip(u, "video", 0.0, p.duration, speed) else VClip(u, "image", 0.0, STILL_SECONDS)
                    }
                    val first = VideoExport.probe(ctx, Uri.parse(clips[0].uri), clips[0].video)
                    val r = VRecipe(clips = clips, filter = filter, aspect = aspect)
                    val size = frameSize(r, first.width, first.height)
                    val out = File(ctx.cacheDir, "debug-video.mp4")
                    val (taken, lat, lon) = withContext(Dispatchers.IO) { TagsApp.get(ctx).db.whenWhere(clips[0].uri) }
                    VideoExport.encode(ctx, r, size, out, VideoExport.Stamp(taken?.takeIf { it > 0 }, lat, lon)) {}
                    val saved = VideoExport.save(ctx, Uri.parse(clips[0].uri), out, taken)
                    out.delete()
                    Log.i("TagsCheck", "edit video -> ${saved.name} ${size.first}x${size.second} ${"%.2f".format(r.length)}")
                }
            } catch (e: Throwable) {
                Log.e("TagsCheck", "edit failed: $e", e)
            }
        }
    }
}
