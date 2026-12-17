package app.tags.ui

import android.net.Uri
import android.widget.Toast
import androidx.activity.compose.BackHandler
import androidx.annotation.OptIn
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.ImageDecoder
import android.graphics.Paint
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.runtime.produceState
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import app.tags.edit.colourPlan
import app.tags.edit.effective
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Redo
import androidx.compose.material.icons.automirrored.rounded.Undo
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.ContentCut
import androidx.compose.material.icons.rounded.Crop
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.Movie
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PhotoFilter
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.RotateLeft
import androidx.compose.material.icons.rounded.RotateRight
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material.icons.rounded.VolumeUp
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.RangeSlider
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableDoubleStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.media3.common.MediaItem
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.ui.AspectRatioFrameLayout
import androidx.media3.ui.PlayerView
import app.tags.TagsApp
import app.tags.data.Item
import app.tags.edit.ADJUST
import app.tags.edit.FILTERS
import app.tags.edit.STILL_SECONDS
import app.tags.edit.VClip
import app.tags.edit.VRecipe
import app.tags.edit.VideoExport
import app.tags.edit.frameSize
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import kotlin.math.max
import kotlin.math.roundToInt

private enum class VTab(val title: String, val icon: ImageVector) {
    Clip("Clip", Icons.Rounded.ContentCut),
    Filters("Filters", Icons.Rounded.PhotoFilter),
    Adjust("Adjust", Icons.Rounded.Tune),
    Frame("Frame", Icons.Rounded.Crop),
    Sound("Sound", Icons.Rounded.VolumeUp),
}
private val SPEEDS = listOf(0.25, 0.5, 1.0, 1.5, 2.0, 3.0, 4.0)
private val SHAPES = listOf("original" to "Original", "9:16" to "9:16", "1:1" to "1:1", "4:5" to "4:5", "16:9" to "16:9")
/** On video the colour adjustments only: blur, sharpening, grain and vignette are photo-only. */
private val VIDEO_ADJUST = ADJUST.filter { it.group != "Detail & effects" }

private fun clock(s: Double): String {
    val t = max(0.0, s)
    val m = (t / 60).toInt()
    return "%d:%04.1f".format(m, t - m * 60)
}

/** The video editor: trim, split, add clips (videos and photos), speed, volume, frame, the
 *  photo editor's filters and colour adjustments. Saving makes "name (edited).mp4". */
@OptIn(UnstableApi::class)
@kotlin.OptIn(ExperimentalMaterial3Api::class)
@Composable
fun VideoEditor(start: List<Item>, onClose: () -> Unit) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    val probes = remember { HashMap<String, VideoExport.Probe>() }
    var r by remember { mutableStateOf(VRecipe()) }
    val hist = remember { mutableStateListOf<VRecipe>() }
    val fut = remember { mutableStateListOf<VRecipe>() }
    var sel by remember { mutableIntStateOf(0) }
    var tab by remember { mutableStateOf(VTab.Clip) }
    var t by remember { mutableDoubleStateOf(0.0) }
    var playing by remember { mutableStateOf(false) }
    var loading by remember { mutableStateOf(true) }
    var saving by remember { mutableStateOf<Job?>(null) }
    var progress by remember { mutableIntStateOf(0) }
    var picking by remember { mutableStateOf(false) }
    var askDiscard by remember { mutableStateOf(false) }

    suspend fun clipsOf(items: List<Item>): List<VClip> = withContext(Dispatchers.IO) {
        items.mapNotNull { it2 ->
            runCatching {
                val p = probes.getOrPut(it2.uri) { VideoExport.probe(ctx, Uri.parse(it2.uri), it2.video) }
                if (it2.video) VClip(it2.uri, "video", 0.0, max(0.2, p.duration)) else VClip(it2.uri, "image", 0.0, STILL_SECONDS)
            }.getOrNull()
        }
    }
    LaunchedEffect(Unit) {
        val clips = clipsOf(start)
        r = VRecipe(clips = clips)
        hist.clear(); hist += r
        loading = false
        if (clips.isEmpty()) {
            Toast.makeText(ctx, "These can't be opened for editing.", Toast.LENGTH_LONG).show()
            onClose()
        }
    }
    fun commit(n: VRecipe) {
        if (n == r) return
        r = n
        hist += n; fut.clear()
        if (hist.size > 100) hist.removeAt(0)
        sel = sel.coerceIn(0, max(0, n.clips.size - 1))
    }
    val dirty = hist.size > 1 && hist.last() != hist.first()
    BackHandler(enabled = saving == null) { if (dirty) askDiscard = true else onClose() }

    // Preview: one ExoPlayer with the clips as a playlist, the look as its video effects.
    val player = remember { ExoPlayer.Builder(ctx).build().apply { repeatMode = Player.REPEAT_MODE_OFF } }
    DisposableEffect(Unit) { onDispose { player.release() } }
    val first = r.clips.firstOrNull()?.let { probes[it.uri] }
    val size = if (first != null) frameSize(r, first.width, first.height) else 1920 to 1080
    var cur by remember { mutableIntStateOf(0) }
    fun applyClip(i: Int) {
        val c = r.clips.getOrNull(i) ?: return
        cur = i
        player.setPlaybackSpeed(c.speed.toFloat())
        player.volume = if (r.mute) 0f else c.volume.toFloat().coerceIn(0f, 1f)
    }
    fun seek(to: Double) {
        if (r.clips.isEmpty()) return
        val (i, local) = r.at(to.coerceIn(0.0, r.length))
        val c = r.clips[i]
        player.seekTo(i, (local * c.speed * 1000).toLong())
        applyClip(i)
        t = to.coerceIn(0.0, r.length)
    }
    // ExoPlayer takes video effects when it is prepared, so a new look re-prepares it at the
    // same moment (a still frame shows the change too).
    val clipsKey = r.clips.map { Triple(it.uri, it.start, it.end) }
    LaunchedEffect(clipsKey, r.filter, r.adj, r.aspect, r.fit, r.rotate, r.size, first) {
        if (r.clips.isEmpty()) return@LaunchedEffect
        delay(120) // a slider sends many changes; prepare once it settles
        val was = player.playWhenReady
        player.stop()
        runCatching { player.setVideoEffects(VideoExport.look(r, size)) }
        player.setMediaItems(r.clips.map { VideoExport.mediaItem(it) }, false)
        player.prepare()
        seek(t)
        player.playWhenReady = was
    }
    LaunchedEffect(r.clips.map { it.speed to it.volume }, r.mute) { applyClip(player.currentMediaItemIndex) }
    DisposableEffect(player) {
        val l = object : Player.Listener {
            override fun onMediaItemTransition(mediaItem: MediaItem?, reason: Int) = applyClip(player.currentMediaItemIndex)
            override fun onIsPlayingChanged(isPlaying: Boolean) { playing = isPlaying }
            override fun onPlaybackStateChanged(state: Int) { if (state == Player.STATE_ENDED) playing = false }
        }
        player.addListener(l)
        onDispose { player.removeListener(l) }
    }
    LaunchedEffect(playing) {
        while (playing) {
            val i = player.currentMediaItemIndex
            val c = r.clips.getOrNull(i)
            if (c != null) t = r.starts()[i] + player.currentPosition / 1000.0 / c.speed
            delay(60)
        }
    }

    fun save() {
        val f = File(ctx.cacheDir, "video-edit.mp4")
        player.pause()
        progress = 0
        saving = scope.launch {
            try {
                val (known, lat, lon) = withContext(Dispatchers.IO) { TagsApp.get(ctx).db.whenWhere(r.clips[0].uri) }
                val taken = known?.takeIf { it > 0 }
                VideoExport.encode(ctx, r, size, f, VideoExport.Stamp(taken, lat, lon)) { progress = it }
                val saved = withContext(Dispatchers.IO) { VideoExport.save(ctx, Uri.parse(r.clips[0].uri), f, taken) }
                Toast.makeText(ctx, "Saved “${saved.name}”${if (saved.beside) " next to the original" else " in Movies › Tags edits"}", Toast.LENGTH_LONG).show()
                hist.clear(); hist += r
                onClose()
            } catch (e: CancellationException) {
                Toast.makeText(ctx, "Stopped. Nothing was saved.", Toast.LENGTH_SHORT).show()
            } catch (e: Exception) {
                Toast.makeText(ctx, "Couldn't save the video: ${VideoExport.why(e)}", Toast.LENGTH_LONG).show()
            } finally {
                f.delete()
                saving = null
            }
        }
    }

    Box(Modifier.fillMaxSize().background(Palette.stage)) {
        Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding()) {
            Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp, vertical = 2.dp), verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = { if (dirty) askDiscard = true else onClose() }) { Icon(Icons.Rounded.Close, "Close", tint = Color.White) }
                Column(Modifier.weight(1f)) {
                    Text("Video", style = MaterialTheme.typography.titleSmall, color = Color.White)
                    Text("${r.clips.size} clip${if (r.clips.size == 1) "" else "s"} · ${clock(r.length)} · ${size.first} × ${size.second}", style = MaterialTheme.typography.labelSmall, color = Palette.muted)
                }
                IconButton(onClick = { fut += hist.removeAt(hist.size - 1); r = hist.last(); sel = sel.coerceIn(0, max(0, r.clips.size - 1)) }, enabled = hist.size > 1) {
                    Icon(Icons.AutoMirrored.Rounded.Undo, "Undo", tint = if (hist.size > 1) Color.White else Palette.faint)
                }
                IconButton(onClick = { val n = fut.removeAt(fut.size - 1); hist += n; r = n }, enabled = fut.isNotEmpty()) {
                    Icon(Icons.AutoMirrored.Rounded.Redo, "Redo", tint = if (fut.isNotEmpty()) Color.White else Palette.faint)
                }
                Button(
                    onClick = { save() }, enabled = r.clips.isNotEmpty() && saving == null && !loading && (dirty || start.size > 1 || start.any { !it.video }),
                    colors = ButtonDefaults.buttonColors(containerColor = Palette.accent, contentColor = Palette.onAccent, disabledContainerColor = Palette.raised2, disabledContentColor = Palette.faint),
                    modifier = Modifier.padding(end = 8.dp),
                ) { Text("Save") }
            }
            // Preview, in the output's shape.
            Box(Modifier.weight(1f).fillMaxWidth().padding(8.dp), contentAlignment = Alignment.Center) {
                val box = Modifier.aspectRatio(size.first.toFloat() / size.second, matchHeightConstraintsFirst = size.second > size.first)
                    .clickable { if (playing) player.pause() else { if (t >= r.length - 0.05) seek(0.0); player.play() } }
                val still = r.clips.getOrNull(cur)?.takeIf { !it.video }
                val stillLook by produceState<ImageBitmap?>(null, still?.uri, r.rotate, r.aspect, r.fit, r.filter, r.adj, size) {
                    value = if (still == null) null else withContext(Dispatchers.Default) { runCatching { stillPreview(ctx, Uri.parse(still.uri), r, size)?.asImageBitmap() }.getOrNull() }
                }
                Box(box) {
                AndroidView(
                    factory = { c ->
                        PlayerView(c).apply {
                            useController = false
                            this.player = player
                            resizeMode = AspectRatioFrameLayout.RESIZE_MODE_FIT
                            setShutterBackgroundColor(android.graphics.Color.BLACK)
                        }
                    },
                    modifier = Modifier.fillMaxSize(),
                )
                // ExoPlayer shows pictures outside its effects, so a still is drawn here with
                // the same turn, frame and colour the saved video gets.
                stillLook?.let { Image(it, null, Modifier.fillMaxSize()) }
                }
            }
            // Play, time, scrubber.
            Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = { if (playing) player.pause() else { if (t >= r.length - 0.05) seek(0.0); player.play() } }) {
                    Icon(if (playing) Icons.Rounded.Pause else Icons.Rounded.PlayArrow, if (playing) "Pause" else "Play", tint = Color.White)
                }
                Text("${clock(t)} / ${clock(r.length)}", style = MaterialTheme.typography.labelMedium, color = Palette.muted)
                Slider(
                    value = if (r.length > 0) (t / r.length).toFloat().coerceIn(0f, 1f) else 0f,
                    onValueChange = { player.pause(); seek(it * r.length) },
                    modifier = Modifier.weight(1f).padding(start = 10.dp),
                    colors = SliderDefaults.colors(thumbColor = Color.White, activeTrackColor = Palette.accent, inactiveTrackColor = Palette.raised2),
                )
            }
            // Clips.
            Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 10.dp, vertical = 6.dp), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                r.clips.forEachIndexed { i, c ->
                    val w = (36 + c.length * 14).coerceIn(56.0, 220.0).dp
                    Box(
                        Modifier.width(w).height(56.dp).clip(RoundedCornerShape(8.dp))
                            .border(if (i == sel) BorderStroke(2.5.dp, Palette.accent) else BorderStroke(1.dp, Palette.line), RoundedCornerShape(8.dp))
                            .clickable { sel = i; player.pause(); seek(r.starts()[i] + 0.001) },
                    ) {
                        ThumbImage(Item(0, c.uri, c.video, 0), Modifier.fillMaxSize(), side = 200)
                        Text(
                            (if (c.speed != 1.0) "${c.speed}× · " else "") + clock(c.length),
                            style = MaterialTheme.typography.labelSmall, color = Color.White,
                            modifier = Modifier.align(Alignment.BottomStart).padding(3.dp).clip(RoundedCornerShape(4.dp)).background(Color(0x99000000)).padding(horizontal = 4.dp),
                        )
                    }
                }
                Box(
                    Modifier.size(56.dp).clip(RoundedCornerShape(8.dp)).background(Palette.raised).clickable { picking = true },
                    contentAlignment = Alignment.Center,
                ) { Icon(Icons.Rounded.Add, "Add clips", tint = Palette.accent) }
            }
            // Tool panel.
            Column(Modifier.fillMaxWidth().height(210.dp).background(Palette.surface).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 10.dp)) {
                val c = r.clips.getOrNull(sel)
                when (tab) {
                    VTab.Clip -> if (c != null) ClipTools(c, probes[c.uri]?.duration ?: c.end, onTrim = { a, b -> r = r.copy(clips = r.clips.toMutableList().also { it[sel] = c.copy(start = a, end = b) }) }, onDone = { commit(r) },
                        onSpeed = { s -> commit(r.copy(clips = r.clips.toMutableList().also { it[sel] = c.copy(speed = s) })) },
                        onSplit = {
                            val (i, local) = r.at(t)
                            val cc = r.clips[i]
                            val at = cc.start + local * cc.speed
                            if (at - cc.start < 0.2 || cc.end - at < 0.2) Toast.makeText(ctx, "Move further into the clip to split it.", Toast.LENGTH_SHORT).show()
                            else { commit(r.copy(clips = r.clips.toMutableList().also { it[i] = cc.copy(end = at); it.add(i + 1, cc.copy(start = at)) })); sel = i + 1 }
                        },
                        onDuplicate = { commit(r.copy(clips = r.clips.toMutableList().also { it.add(sel + 1, c) })); sel++ },
                        onMove = { d -> val j = sel + d; if (j in r.clips.indices) { commit(r.copy(clips = r.clips.toMutableList().also { l -> l[sel] = l[j]; l[j] = c })); sel = j } },
                        onRemove = { commit(r.copy(clips = r.clips.toMutableList().also { it.removeAt(sel) })) },
                    )
                    VTab.Filters -> Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        for ((k, f) in FILTERS) Chip(f.name, r.filter == k) { commit(r.copy(filter = k)) }
                    }
                    VTab.Adjust -> for (a in VIDEO_ADJUST) {
                        LabelledSlider(a.name, (r.adj[a.key] ?: 0).toFloat(), a.lo.toFloat(), a.hi.toFloat(), { v -> r = r.copy(adj = r.adj + (a.key to v.roundToInt())) }, { commit(r) }) { "%+d".format(it.roundToInt()) }
                    }
                    VTab.Frame -> {
                        Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            for ((k, label) in SHAPES) Chip(label, r.aspect == k) { commit(r.copy(aspect = k)) }
                        }
                        Spacer(Modifier.height(10.dp))
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                            Chip("Fill (crop)", r.fit == "fill") { commit(r.copy(fit = "fill")) }
                            Chip("Fit (black bars)", r.fit == "fit") { commit(r.copy(fit = "fit")) }
                            IconButton(onClick = { commit(r.copy(rotate = (r.rotate + 3) % 4)) }) { Icon(Icons.Rounded.RotateLeft, "Turn left", tint = Color.White) }
                            IconButton(onClick = { commit(r.copy(rotate = (r.rotate + 1) % 4)) }) { Icon(Icons.Rounded.RotateRight, "Turn right", tint = Color.White) }
                        }
                        Spacer(Modifier.height(10.dp))
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            for ((s, label) in listOf(720 to "720p", 1080 to "1080p", 2160 to "4K")) Chip(label, r.size == s) { commit(r.copy(size = s)) }
                        }
                    }
                    VTab.Sound -> {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text("Mute the whole video", style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
                            Switch(checked = r.mute, onCheckedChange = { commit(r.copy(mute = it)) }, colors = SwitchDefaults.colors(checkedTrackColor = Palette.accent))
                        }
                        if (c != null && c.video) {
                            LabelledSlider("Clip ${sel + 1} volume", (c.volume * 100).toFloat(), 0f, 200f, { v -> r = r.copy(clips = r.clips.toMutableList().also { it[sel] = c.copy(volume = v / 100.0) }) }, { commit(r) }) { "${it.roundToInt()}%" }
                            Text("Over 100% is louder in the saved video; the preview plays at most full volume.", style = MaterialTheme.typography.bodySmall, color = Palette.faint)
                        } else Text("Photos are silent.", style = MaterialTheme.typography.bodySmall, color = Palette.faint)
                    }
                }
            }
            Row(Modifier.fillMaxWidth().background(Palette.bg).padding(4.dp), horizontalArrangement = Arrangement.SpaceEvenly) {
                for (x in VTab.entries) {
                    val on = x == tab
                    Column(Modifier.weight(1f).clip(RoundedCornerShape(10.dp)).clickable { tab = x }.padding(vertical = 6.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                        Icon(x.icon, null, tint = if (on) Palette.accent else Palette.muted, modifier = Modifier.size(22.dp))
                        Text(x.title, style = MaterialTheme.typography.labelSmall, color = if (on) Palette.text else Palette.muted)
                    }
                }
            }
        }
        val job = saving
        if (job != null) {
            Box(Modifier.fillMaxSize().background(Color(0xB0000000)).clickable(enabled = true) {}, contentAlignment = Alignment.Center) {
                Column(Modifier.padding(32.dp).clip(RoundedCornerShape(16.dp)).background(Palette.surface).padding(20.dp)) {
                    Text("Saving the video", style = MaterialTheme.typography.titleMedium)
                    Spacer(Modifier.height(12.dp))
                    LinearProgressIndicator(progress = { progress / 100f }, color = Palette.accent, trackColor = Palette.raised2, modifier = Modifier.width(240.dp))
                    Text("$progress%", style = MaterialTheme.typography.labelMedium, color = Palette.muted, modifier = Modifier.padding(top = 6.dp))
                    TextButton(onClick = { job.cancel() }, modifier = Modifier.align(Alignment.End)) { Text("Stop", color = Palette.accent) }
                }
            }
        }
    }
    if (askDiscard) {
        AlertDialog(
            onDismissRequest = { askDiscard = false },
            title = { Text("Discard this edit?") },
            text = { Text("The video hasn't been saved.") },
            confirmButton = { TextButton(onClick = { askDiscard = false; onClose() }) { Text("Discard", color = Palette.accent) } },
            dismissButton = { TextButton(onClick = { askDiscard = false }) { Text("Keep editing") } },
            containerColor = Palette.surface,
        )
    }
    if (picking) {
        ModalBottomSheet(onDismissRequest = { picking = false }, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true), containerColor = Palette.surface) {
            val all = remember { TagsApp.get(ctx).db.library() }
            val picked = remember { mutableStateListOf<Item>() }
            Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("Add clips", style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
                Button(
                    onClick = {
                        val add = picked.toList(); picking = false
                        scope.launch {
                            val clips = clipsOf(add)
                            val at = if (r.clips.isEmpty()) 0 else sel + 1
                            commit(r.copy(clips = r.clips.toMutableList().also { it.addAll(at, clips) }))
                            sel = at
                        }
                    },
                    enabled = picked.isNotEmpty(),
                    colors = ButtonDefaults.buttonColors(containerColor = Palette.accent, contentColor = Palette.onAccent),
                ) { Text(if (picked.isEmpty()) "Add" else "Add ${picked.size}") }
            }
            LazyVerticalGrid(GridCells.Adaptive(96.dp), Modifier.fillMaxWidth().height(480.dp).padding(8.dp), horizontalArrangement = Arrangement.spacedBy(3.dp), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                items(all, key = { it.id }) { it2 ->
                    val on = picked.any { p -> p.id == it2.id }
                    Box(Modifier.aspectRatio(1f).clickable { if (on) picked.removeAll { p -> p.id == it2.id } else picked += it2 }) {
                        ThumbImage(it2, Modifier.fillMaxSize(), side = 240)
                        if (it2.video) Icon(Icons.Rounded.Movie, null, tint = Color.White, modifier = Modifier.align(Alignment.BottomStart).padding(4.dp).size(16.dp))
                        if (on) Box(Modifier.fillMaxSize().border(3.dp, Palette.accent)) {
                            Icon(Icons.Rounded.Check, null, tint = Palette.onAccent, modifier = Modifier.align(Alignment.TopEnd).padding(4.dp).clip(RoundedCornerShape(10.dp)).background(Palette.accent).size(20.dp))
                        }
                    }
                }
            }
        }
    }
}

/** A picture clip as the saved video shows it: turned, framed (fill or fit) into the output
 *  shape at preview size, and coloured by the photo editor's develop(). */
private fun stillPreview(ctx: android.content.Context, uri: Uri, r: VRecipe, size: Pair<Int, Int>): Bitmap? {
    val k = 720f / max(size.first, size.second)
    val ow = max(2, (size.first * k).roundToInt()); val oh = max(2, (size.second * k).roundToInt())
    val src = ImageDecoder.decodeBitmap(ImageDecoder.createSource(ctx.contentResolver, uri)) { d, info, _ ->
        d.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
        val long = max(info.size.width, info.size.height)
        if (long > 1440) d.setTargetSampleSize(long / 1440)
    }
    val out = Bitmap.createBitmap(ow, oh, Bitmap.Config.ARGB_8888)
    val cv = Canvas(out)
    cv.drawColor(android.graphics.Color.BLACK)
    val q = ((r.rotate % 4) + 4) % 4
    val sw = if (q % 2 == 1) src.height else src.width
    val sh = if (q % 2 == 1) src.width else src.height
    val sc = if (r.fit == "fit") minOf(ow.toFloat() / sw, oh.toFloat() / sh) else max(ow.toFloat() / sw, oh.toFloat() / sh)
    cv.translate(ow / 2f, oh / 2f)
    cv.rotate(90f * q)
    cv.scale(sc, sc)
    cv.drawBitmap(src, -src.width / 2f, -src.height / 2f, Paint(Paint.FILTER_BITMAP_FLAG))
    src.recycle()
    // Colour only, as the video's LUT: a filter's vignette or grain is photo-only.
    val plan = colourPlan(effective(r.look()))
    if (!plan.flat) {
        val d = IntArray(ow * oh)
        out.getPixels(d, 0, ow, 0, 0, ow, oh)
        val m = plan.m
        fun ch(x: Float) = (x.coerceIn(0f, 255f) + 0.5f).toInt()
        for (i in d.indices) {
            val p = d[i]
            val x = plan.luts[0][(p shr 16) and 255].toFloat(); val y = plan.luts[1][(p shr 8) and 255].toFloat(); val z = plan.luts[2][p and 255].toFloat()
            d[i] = (0xFF shl 24) or (ch(m[0] * x + m[1] * y + m[2] * z) shl 16) or (ch(m[3] * x + m[4] * y + m[5] * z) shl 8) or ch(m[6] * x + m[7] * y + m[8] * z)
        }
        out.setPixels(d, 0, ow, 0, 0, ow, oh)
    }
    return out
}

@kotlin.OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ClipTools(
    c: VClip, sourceLength: Double, onTrim: (Double, Double) -> Unit, onDone: () -> Unit, onSpeed: (Double) -> Unit,
    onSplit: () -> Unit, onDuplicate: () -> Unit, onMove: (Int) -> Unit, onRemove: () -> Unit,
) {
    if (c.video) {
        Text("Trim · ${clock(c.start)} – ${clock(c.end)} of ${clock(sourceLength)}", style = MaterialTheme.typography.labelMedium, color = Palette.muted)
        RangeSlider(
            value = c.start.toFloat()..c.end.toFloat(),
            onValueChange = { v -> if (v.endInclusive - v.start >= 0.2f) onTrim(v.start.toDouble(), v.endInclusive.toDouble()) },
            onValueChangeFinished = onDone,
            valueRange = 0f..max(0.2, sourceLength).toFloat(),
            colors = SliderDefaults.colors(thumbColor = Color.White, activeTrackColor = Palette.accent, inactiveTrackColor = Palette.raised2),
        )
        Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            for (s in SPEEDS) Chip("${if (s % 1.0 == 0.0) s.toInt().toString() else s.toString()}×", c.speed == s) { onSpeed(s) }
        }
    } else {
        LabelledSlider("On screen", (c.end - c.start).toFloat(), 1f, 15f, { v -> onTrim(0.0, (v * 2).roundToInt() / 2.0) }, onDone) { "%.1f s".format(it) }
    }
    Row(Modifier.padding(top = 8.dp).horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Chip("Split at playhead", false, onSplit)
        Chip("Duplicate", false, onDuplicate)
        Chip("Earlier", false) { onMove(-1) }
        Chip("Later", false) { onMove(1) }
        Chip("Remove", false, onRemove)
    }
}

@Composable
private fun Chip(label: String, on: Boolean, onClick: () -> Unit) {
    Text(
        label, style = MaterialTheme.typography.labelLarge, color = if (on) Palette.onAccent else Palette.text,
        maxLines = 1, overflow = TextOverflow.Ellipsis,
        modifier = Modifier.clip(RoundedCornerShape(50)).background(if (on) Palette.accent else Palette.raised)
            .border(1.dp, if (on) Palette.accent else Palette.line, RoundedCornerShape(50))
            .clickable(onClick = onClick).padding(horizontal = 14.dp, vertical = 8.dp),
    )
}

@Composable
private fun LabelledSlider(label: String, value: Float, lo: Float, hi: Float, onChange: (Float) -> Unit, onDone: () -> Unit, fmt: (Float) -> String) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(label, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
        Text(fmt(value), style = MaterialTheme.typography.labelMedium, color = Palette.muted)
    }
    Slider(
        value = value, onValueChange = onChange, onValueChangeFinished = onDone, valueRange = lo..hi,
        colors = SliderDefaults.colors(thumbColor = Color.White, activeTrackColor = Palette.accent, inactiveTrackColor = Palette.raised2),
    )
}
