package app.tags.ui

import android.graphics.Bitmap
import android.net.Uri
import android.widget.Toast
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Redo
import androidx.compose.material.icons.automirrored.rounded.Undo
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.AutoFixHigh
import androidx.compose.material.icons.rounded.BlurOn
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Contrast
import androidx.compose.material.icons.rounded.ContentCut
import androidx.compose.material.icons.rounded.Crop
import androidx.compose.material.icons.rounded.CropSquare
import androidx.compose.material.icons.rounded.DarkMode
import androidx.compose.material.icons.rounded.Details
import androidx.compose.material.icons.rounded.Draw
import androidx.compose.material.icons.rounded.Exposure
import androidx.compose.material.icons.rounded.Flip
import androidx.compose.material.icons.rounded.Grain
import androidx.compose.material.icons.rounded.GridOn
import androidx.compose.material.icons.rounded.LightMode
import androidx.compose.material.icons.rounded.NorthEast
import androidx.compose.material.icons.rounded.Palette
import androidx.compose.material.icons.rounded.PhotoFilter
import androidx.compose.material.icons.rounded.RestartAlt
import androidx.compose.material.icons.rounded.RotateLeft
import androidx.compose.material.icons.rounded.RotateRight
import androidx.compose.material.icons.rounded.Straighten
import androidx.compose.material.icons.rounded.Thermostat
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material.icons.rounded.Vignette
import androidx.compose.material.icons.rounded.WaterDrop
import androidx.compose.material.icons.rounded.Flare
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import app.tags.data.Item
import app.tags.edit.ADJUST
import app.tags.edit.Crop
import app.tags.edit.Cutout
import app.tags.edit.Enhance
import app.tags.edit.FILTERS
import app.tags.edit.Job
import app.tags.edit.MARK_COLORS
import app.tags.edit.Mark
import app.tags.edit.Recipe
import app.tags.edit.Session
import app.tags.edit.Stopped
import app.tags.edit.autoAdjust
import app.tags.edit.clampCrop
import app.tags.edit.develop
import app.tags.edit.fitAspect
import app.tags.edit.frameOf
import app.tags.edit.turn
import app.tags.index.IndexWorker
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sin

private enum class EdTab(val title: String, val icon: ImageVector) {
    Adjust("Adjust", Icons.Rounded.Tune),
    Filters("Filters", Icons.Rounded.PhotoFilter),
    Crop("Crop", Icons.Rounded.Crop),
    Markup("Markup", Icons.Rounded.Draw),
    Ai("AI tools", Icons.Rounded.AutoAwesome),
}

private val ADJ_ICON = mapOf(
    "exposure" to Icons.Rounded.Exposure, "brightness" to Icons.Rounded.LightMode, "contrast" to Icons.Rounded.Contrast,
    "highlights" to Icons.Rounded.Flare, "shadows" to Icons.Rounded.DarkMode, "saturation" to Icons.Rounded.WaterDrop,
    "warmth" to Icons.Rounded.Thermostat, "tint" to Icons.Rounded.Palette, "sharpness" to Icons.Rounded.Details,
    "blur" to Icons.Rounded.BlurOn, "grain" to Icons.Rounded.Grain, "vignette" to Icons.Rounded.Vignette,
)

private val RATIOS = listOf("Free" to 0f, "Original" to -1f, "Square" to 1f, "4:5" to 4f / 5, "3:2" to 3f / 2, "16:9" to 16f / 9, "9:16" to 9f / 16, "5:4" to 5f / 4)

private class Busy(val title: String, val job: Job? = null, val progress: Boolean = false)

/** The photo editor: adjustments, filters, crop and rotate, markup, and the AI tools, as on the
 *  desktop. Edits are kept as a recipe and drawn live on a screen-sized preview; saving draws
 *  them once more at full size into a new file. The original is never changed. */
@Composable
fun Editor(item: Item, onClose: () -> Unit) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    var session by remember { mutableStateOf<Session?>(null) }
    var failed by remember { mutableStateOf<String?>(null) }
    var live by remember { mutableStateOf(Recipe()) }
    var tick by remember { mutableIntStateOf(0) }
    var tab by remember { mutableStateOf(EdTab.Adjust) }
    var shown by remember { mutableStateOf<ImageBitmap?>(null) }
    var shownWhole by remember { mutableStateOf(false) }
    var busy by remember { mutableStateOf<Busy?>(null) }
    var askDiscard by remember { mutableStateOf(false) }
    var comparing by remember { mutableStateOf(false) }
    var aspect by remember { mutableFloatStateOf(0f) }
    var tool by remember { mutableStateOf("pen") }
    var color by remember { mutableIntStateOf(MARK_COLORS[0]) }
    var width by remember { mutableFloatStateOf(5f) }
    var selected by remember { mutableStateOf("exposure") }
    val requests = remember { MutableStateFlow<Pair<Recipe, Boolean>?>(null) }

    LaunchedEffect(item.uri) {
        try {
            session = withContext(Dispatchers.IO) { Session.open(ctx, Uri.parse(item.uri)) }
        } catch (e: OutOfMemoryError) {
            failed = "This picture is too big to edit with this phone's memory."
        } catch (e: Exception) {
            failed = "This picture can't be opened for editing. The file may be damaged, or in a format this phone can't read."
        }
    }
    // One render at a time, always of the latest recipe: slider moves in between are skipped.
    LaunchedEffect(session) {
        val s = session ?: return@LaunchedEffect
        requests.filterNotNull().collect { (r, whole) ->
            val b = withContext(Dispatchers.Default) { runCatching { s.preview(r, whole) }.getOrNull() }
            if (b != null) { shown = b.asImageBitmap(); shownWhole = whole }
        }
    }
    val whole = tab == EdTab.Crop
    LaunchedEffect(live, whole, session) { if (session != null) requests.value = (if (whole) live.copy(crop = Crop(), marks = emptyList()) else live) to whole }

    fun commit(r: Recipe = live) {
        val s = session ?: return
        s.commit(r); live = s.recipe; tick++
    }
    fun jump(f: (Session) -> Unit) {
        val s = session ?: return
        f(s); live = s.recipe; tick++
    }
    val s = session
    val dirty = remember(tick, s) { s?.dirty == true }

    BackHandler(enabled = busy == null) { if (dirty) askDiscard = true else onClose() }

    fun runTool(kind: String, scale: Int = 1) {
        val ss = session ?: return
        val job = Job()
        busy = Busy(if (kind == "cutout") "Removing the background" else if (scale == 1) "Enhancing" else "Enhancing to ×$scale", job, progress = kind == "enhance")
        scope.launch {
            val t0 = System.currentTimeMillis()
            try {
                val result = withContext(Dispatchers.Default) {
                    val src = ss.render(ss.recipe, edits = false)
                    try {
                        if (kind == "cutout") Cutout.run(ctx, src, job) else Enhance.run(ctx, src, scale, job)
                    } finally { src.recycle() }
                }
                ss.apply(result, kind)
                live = ss.recipe; tick++
                val secs = (System.currentTimeMillis() - t0) / 1000.0
                Toast.makeText(
                    ctx,
                    if (kind == "cutout") "Background removed in ${seconds(secs)}." else "Enhanced to ${"%,d × %,d".format(result.width, result.height)} in ${seconds(secs)}.",
                    Toast.LENGTH_LONG,
                ).show()
            } catch (e: Stopped) {
                Toast.makeText(ctx, "Stopped. Nothing was changed.", Toast.LENGTH_SHORT).show()
            } catch (e: OutOfMemoryError) {
                Toast.makeText(ctx, "Not enough memory for that on this phone. Try a smaller size, or crop first.", Toast.LENGTH_LONG).show()
            } catch (e: Exception) {
                Toast.makeText(ctx, "That didn't work: ${e.message}", Toast.LENGTH_LONG).show()
            } finally {
                busy = null
            }
        }
    }

    fun save() {
        val ss = session ?: return
        busy = Busy(if (ss.capped) "Saving at 16 MP" else "Saving at full size")
        scope.launch {
            try {
                val saved = withContext(Dispatchers.IO) { ss.save(ctx) }
                IndexWorker.start(ctx)
                val size = if (ss.capped) " at 16 MP (the original is %d MP; edits are capped to fit the phone's memory)".format(Math.round(ss.originalPixels / 1e6)) else ""
                Toast.makeText(ctx, "Saved “${saved.name}” " + (if (saved.nextToOriginal) "next to the original" else "in Pictures › Tags edits") + size, Toast.LENGTH_LONG).show()
                onClose()
            } catch (e: OutOfMemoryError) {
                Toast.makeText(ctx, "Not enough memory to save this at full size.", Toast.LENGTH_LONG).show()
            } catch (e: Exception) {
                Toast.makeText(ctx, "Couldn't save: ${e.message}", Toast.LENGTH_LONG).show()
            } finally {
                busy = null
            }
        }
    }

    Box(Modifier.fillMaxSize().background(Palette.stage)) {
        Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding()) {
            // Top bar: close, undo, redo, save.
            Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp, vertical = 2.dp), verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = { if (dirty) askDiscard = true else onClose() }) { Icon(Icons.Rounded.Close, "Close", tint = Color.White) }
                Spacer(Modifier.weight(1f))
                val canUndo = remember(tick, s) { s?.canUndo == true }
                val canRedo = remember(tick, s) { s?.canRedo == true }
                IconButton(onClick = { jump { it.undo() } }, enabled = canUndo) {
                    Icon(Icons.AutoMirrored.Rounded.Undo, "Undo", tint = if (canUndo) Color.White else Palette.faint)
                }
                IconButton(onClick = { jump { it.redo() } }, enabled = canRedo) {
                    Icon(Icons.AutoMirrored.Rounded.Redo, "Redo", tint = if (canRedo) Color.White else Palette.faint)
                }
                Spacer(Modifier.width(6.dp))
                Button(
                    onClick = { save() }, enabled = dirty && busy == null,
                    colors = ButtonDefaults.buttonColors(containerColor = Palette.accent, contentColor = Palette.onAccent, disabledContainerColor = Palette.raised2, disabledContentColor = Palette.faint),
                    modifier = Modifier.padding(end = 8.dp),
                ) { Text("Save") }
            }
            BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
                val wide = maxWidth > maxHeight && maxWidth >= 600.dp
                val panelMax = maxHeight * 0.5f
                val stage = @Composable { m: Modifier ->
                    Stage(
                        image = if (comparing && s != null) s.bases[0].preview.asImageBitmap() else shown,
                        modifier = m,
                        tab = tab,
                        recipe = live,
                        session = s,
                        whole = shownWhole,
                        comparing = comparing,
                        aspect = aspect,
                        tool = tool, color = color, width = width,
                        onCompare = { comparing = it },
                        onCrop = { c, done -> live = live.copy(crop = c); if (done) commit() },
                        onMark = { m2 -> commit(live.copy(marks = live.marks + m2)) },
                    )
                }
                val panel = @Composable { m: Modifier ->
                    Column(m) {
                        if (s != null) {
                            Box(Modifier.weight(1f, fill = false)) {
                                when (tab) {
                                    EdTab.Adjust -> AdjustPanel(live, selected, { selected = it }, onChange = { live = it }, onDone = { commit() }, onAuto = {
                                        val a = autoAdjust(s.preview(live.copy(adj = emptyMap(), filter = "none", marks = emptyList())))
                                        commit(live.copy(adj = live.adj.filterKeys { it !in setOf("exposure", "contrast", "shadows", "highlights", "saturation", "warmth") } + a))
                                        Toast.makeText(ctx, "Auto adjusted. Fine-tune with the sliders, or Undo.", Toast.LENGTH_SHORT).show()
                                    })
                                    EdTab.Filters -> FiltersPanel(s, live) { commit(live.copy(filter = it)) }
                                    EdTab.Crop -> CropPanel(live, aspect, onAspect = { r ->
                                        aspect = r
                                        if (r != 0f) {
                                            val b = s.bases[live.base].full
                                            commit(live.copy(crop = fitAspect(live, b.width, b.height, ratioOf(r, s, live))))
                                        }
                                    }, onChange = { live = it }, onCommit = { commit() }, onDone = { commit(it) })
                                    EdTab.Markup -> MarkupPanel(live, tool, color, width, { tool = it }, { color = it }, { width = it }) { commit(live.copy(marks = emptyList())) }
                                    EdTab.Ai -> AiPanel(s, live, onRun = { k, sc -> runTool(k, sc) }, onMix = { live = live.copy(mix = it) }, onMixDone = { commit() })
                                }
                            }
                        }
                        Tabs(tab) { tab = it; comparing = false }
                    }
                }
                if (wide) {
                    Row(Modifier.fillMaxSize()) {
                        stage(Modifier.weight(1f).fillMaxHeight())
                        panel(Modifier.width(380.dp).fillMaxHeight().background(Palette.bg))
                    }
                } else {
                    Column(Modifier.fillMaxSize()) {
                        stage(Modifier.weight(1f).fillMaxWidth())
                        panel(Modifier.fillMaxWidth().heightIn(max = panelMax).background(Palette.bg))
                    }
                }
            }
        }
        if (s == null) {
            Column(Modifier.align(Alignment.Center).padding(32.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                val f = failed
                if (f == null) CircularProgressIndicator(color = Palette.accent)
                else {
                    Text(f, color = Color.White, textAlign = TextAlign.Center, style = MaterialTheme.typography.bodyLarge)
                    TextButton(onClick = onClose) { Text("Close", color = Palette.accent) }
                }
            }
        }
        busy?.let { BusyOverlay(it) }
    }
    if (askDiscard) {
        AlertDialog(
            onDismissRequest = { askDiscard = false },
            title = { Text("Discard your edits?") },
            text = { Text("The original stays as it is either way.") },
            confirmButton = { TextButton(onClick = { askDiscard = false; onClose() }) { Text("Discard", color = Palette.accent) } },
            dismissButton = { TextButton(onClick = { askDiscard = false }) { Text("Keep editing", color = Palette.text) } },
            containerColor = Palette.surface,
        )
    }
}

/** An aspect choice as width / height of the output: -1 is the picture's own. */
private fun ratioOf(aspect: Float, s: Session?, r: Recipe): Float {
    if (aspect != -1f) return aspect
    val b = s?.bases?.get(r.base)?.full ?: return 1f
    return if (r.rot % 2 != 0) b.height.toFloat() / b.width else b.width.toFloat() / b.height
}

private fun seconds(s: Double): String = if (s < 60) "${max(1, s.roundToInt())} s" else "${(s / 60).toInt()} min ${(s % 60).roundToInt()} s"

/** Where the picture lies in a box, fitted with a margin. */
private fun fit(img: IntSize, box: Size, margin: Float): Rect {
    val bw = box.width - 2 * margin; val bh = box.height - 2 * margin
    val k = min(bw / img.width, bh / img.height)
    // Whole pixels, so the picture and what's drawn over it line up exactly.
    val w = (img.width * k).roundToInt().toFloat(); val h = (img.height * k).roundToInt().toFloat()
    return Rect(Offset(((box.width - w) / 2).roundToInt().toFloat(), ((box.height - h) / 2).roundToInt().toFloat()), Size(w, h))
}

@Composable
private fun Stage(
    image: ImageBitmap?,
    modifier: Modifier,
    tab: EdTab,
    recipe: Recipe,
    session: Session?,
    whole: Boolean,
    comparing: Boolean,
    aspect: Float,
    tool: String,
    color: Int,
    width: Float,
    onCompare: (Boolean) -> Unit,
    onCrop: (Crop, Boolean) -> Unit,
    onMark: (Mark) -> Unit,
) {
    val density = LocalDensity.current
    val current by rememberUpdatedState(recipe)
    val margin = with(density) { (if (tab == EdTab.Crop) 22.dp else 12.dp).toPx() }
    var boxSize by remember { mutableStateOf(Size.Zero) }
    var drawing by remember { mutableStateOf<Mark?>(null) }
    val cropping = tab == EdTab.Crop && whole && !comparing
    val gestures = when {
        cropping -> Modifier.pointerInput(recipe.base, recipe.rot, aspect, image?.width, image?.height) {
            val img = image ?: return@pointerInput
            var mode = ""
            var c = recipe.crop
            val grab = 30.dp.toPx()
            detectDragGestures(
                onDragStart = { p ->
                    c = current.crop
                    val r = fit(IntSize(img.width, img.height), boxSize, margin)
                    val x0 = r.left + c.x * r.width; val y0 = r.top + c.y * r.height
                    val x1 = x0 + c.w * r.width; val y1 = y0 + c.h * r.height
                    val nl = abs(p.x - x0) < grab; val nr = abs(p.x - x1) < grab
                    val nt = abs(p.y - y0) < grab; val nb = abs(p.y - y1) < grab
                    val inX = p.x in x0 - grab..x1 + grab; val inY = p.y in y0 - grab..y1 + grab
                    mode = when {
                        nl && nt -> "tl"; nr && nt -> "tr"; nl && nb -> "bl"; nr && nb -> "br"
                        aspect == 0f && nl && inY -> "l"; aspect == 0f && nr && inY -> "r"
                        aspect == 0f && nt && inX -> "t"; aspect == 0f && nb && inX -> "b"
                        p.x in x0..x1 && p.y in y0..y1 -> "move"
                        else -> ""
                    }
                },
                onDragEnd = { if (mode.isNotEmpty()) onCrop(c, true); mode = "" },
                onDragCancel = { if (mode.isNotEmpty()) onCrop(c, true); mode = "" },
            ) { ch, d ->
                if (mode.isEmpty()) return@detectDragGestures
                ch.consume()
                val r = fit(IntSize(img.width, img.height), boxSize, margin)
                val dx = d.x / r.width; val dy = d.y / r.height
                c = dragCrop(c, mode, dx, dy, if (aspect == 0f) 0f else ratioOf(aspect, session, current), img.width.toFloat() / img.height)
                onCrop(c, false)
            }
        }
        tab == EdTab.Markup && !comparing -> Modifier.pointerInput(tool, color, width, image?.width, image?.height) {
            val img = image ?: return@pointerInput
            fun norm(p: Offset): Pair<Float, Float> {
                val r = fit(IntSize(img.width, img.height), boxSize, margin)
                return ((p.x - r.left) / r.width).coerceIn(0f, 1f) to ((p.y - r.top) / r.height).coerceIn(0f, 1f)
            }
            detectDragGestures(
                onDragStart = { p ->
                    // Only strokes that start on the picture (a little leeway at its edges).
                    val r = fit(IntSize(img.width, img.height), boxSize, margin).inflate(12.dp.toPx())
                    if (r.contains(p)) { val q = norm(p); drawing = Mark(tool, color, width, listOf(q, q)) }
                },
                onDragEnd = { drawing?.let { onMark(it) }; drawing = null },
                onDragCancel = { drawing = null },
            ) { ch, _ ->
                if (drawing == null) return@detectDragGestures
                ch.consume()
                val q = norm(ch.position)
                drawing = drawing?.let { m -> if (m.t == "pen") m.copy(pts = m.pts + q) else m.copy(pts = listOf(m.pts[0], q)) }
            }
        }
        else -> Modifier.pointerInput(Unit) {
            detectTapGestures(onPress = { onCompare(true); tryAwaitRelease(); onCompare(false) })
        }
    }
    Box(modifier.then(gestures).semantics { contentDescription = "Picture being edited" }) {
        Canvas(Modifier.fillMaxSize()) {
            boxSize = size
            val img = image ?: return@Canvas
            val r = fit(IntSize(img.width, img.height), size, margin)
            if (session?.transparent == true && !comparing) {
                // A checkerboard shows where the picture is see-through.
                val sq = 10.dp.toPx()
                drawRect(Color(0xFF3A3A3C), r.topLeft, r.size)
                var y = r.top; var row = 0
                while (y < r.bottom) {
                    var x = r.left + (row % 2) * sq
                    while (x < r.right) {
                        drawRect(Color(0xFF2A2A2C), Offset(x, y), Size(min(sq, r.right - x), min(sq, r.bottom - y)))
                        x += 2 * sq
                    }
                    y += sq; row++
                }
            }
            drawImage(
                img, srcOffset = IntOffset.Zero, srcSize = IntSize(img.width, img.height),
                dstOffset = IntOffset(r.left.roundToInt(), r.top.roundToInt()), dstSize = IntSize(r.width.roundToInt(), r.height.roundToInt()),
                filterQuality = FilterQuality.High,
            )
            if (cropping) cropOverlay(r, recipe.crop)
            drawing?.let { markOverlay(it, r) }
        }
        if (comparing) {
            Text(
                "Original", color = Color.White, style = MaterialTheme.typography.labelLarge,
                modifier = Modifier.align(Alignment.TopCenter).padding(top = 10.dp).clip(CircleShape).background(Color(0x99000000)).padding(horizontal = 12.dp, vertical = 5.dp),
            )
        }
    }
}

/** Move or resize the crop by a drag of (dx, dy), as fractions of the picture. `frame` is the
 *  turned picture's width / height. With a ratio set (output width / height), a corner keeps
 *  it, pivoting on the opposite corner. */
private fun dragCrop(c: Crop, mode: String, dx: Float, dy: Float, ratio: Float, frame: Float): Crop {
    val min = 0.05f
    if (mode == "move") return Crop((c.x + dx).coerceIn(0f, 1 - c.w), (c.y + dy).coerceIn(0f, 1 - c.h), c.w, c.h)
    var x0 = c.x; var y0 = c.y; var x1 = c.x + c.w; var y1 = c.y + c.h
    if ('l' in mode) x0 = (x0 + dx).coerceIn(0f, x1 - min)
    if ('r' in mode) x1 = (x1 + dx).coerceIn(x0 + min, 1f)
    if ('t' in mode) y0 = (y0 + dy).coerceIn(0f, y1 - min)
    if ('b' in mode) y1 = (y1 + dy).coerceIn(y0 + min, 1f)
    if (ratio != 0f && mode.length == 2) {
        val ax = if ('l' in mode) c.x + c.w else c.x
        val ay = if ('t' in mode) c.y + c.h else c.y
        var w = abs((if ('l' in mode) x0 else x1) - ax).coerceAtLeast(min)
        var h = w * frame / ratio
        val maxH = if ('t' in mode) ay else 1 - ay
        if (h > maxH) { h = maxH; w = h * ratio / frame }
        x0 = if ('l' in mode) ax - w else ax; x1 = x0 + w
        y0 = if ('t' in mode) ay - h else ay; y1 = y0 + h
    }
    return clampCrop(Crop(x0, y0, x1 - x0, y1 - y0))
}

private fun DrawScope.cropOverlay(r: Rect, c: Crop) {
    val x0 = r.left + c.x * r.width; val y0 = r.top + c.y * r.height
    val w = c.w * r.width; val h = c.h * r.height
    val dim = Color(0xA6000000)
    drawRect(dim, Offset(r.left, r.top), Size(r.width, y0 - r.top))
    drawRect(dim, Offset(r.left, y0 + h), Size(r.width, r.bottom - y0 - h))
    drawRect(dim, Offset(r.left, y0), Size(x0 - r.left, h))
    drawRect(dim, Offset(x0 + w, y0), Size(r.right - x0 - w, h))
    val thin = Color(0x66FFFFFF)
    for (i in 1..2) {
        drawLine(thin, Offset(x0 + w * i / 3, y0), Offset(x0 + w * i / 3, y0 + h), 1.dp.toPx())
        drawLine(thin, Offset(x0, y0 + h * i / 3), Offset(x0 + w, y0 + h * i / 3), 1.dp.toPx())
    }
    drawRect(Color.White, Offset(x0, y0), Size(w, h), style = Stroke(1.5.dp.toPx()))
    val l = min(22.dp.toPx(), min(w, h) / 2); val t = 4.dp.toPx()
    for ((cx, cy) in listOf(x0 to y0, x0 + w to y0, x0 to y0 + h, x0 + w to y0 + h)) {
        val sx = if (cx == x0) 1 else -1; val sy = if (cy == y0) 1 else -1
        drawLine(Color.White, Offset(cx, cy), Offset(cx + sx * l, cy), t, cap = StrokeCap.Round)
        drawLine(Color.White, Offset(cx, cy), Offset(cx, cy + sy * l), t, cap = StrokeCap.Round)
    }
}

private fun DrawScope.markOverlay(m: Mark, r: Rect) {
    val col = Color(m.color)
    val sw = m.width / 1000f * hypot(r.width, r.height)
    fun at(p: Pair<Float, Float>) = Offset(r.left + p.first * r.width, r.top + p.second * r.height)
    when (m.t) {
        "pen" -> {
            val path = Path()
            m.pts.forEachIndexed { i, p -> val o = at(p); if (i == 0) path.moveTo(o.x, o.y) else path.lineTo(o.x, o.y) }
            drawPath(path, col, style = Stroke(sw, cap = StrokeCap.Round, join = StrokeJoin.Round))
        }
        "rect", "blur" -> {
            val a = at(m.pts[0]); val b = at(m.pts[1])
            val tl = Offset(min(a.x, b.x), min(a.y, b.y)); val sz = Size(abs(a.x - b.x), abs(a.y - b.y))
            if (m.t == "rect") drawRect(col, tl, sz, style = Stroke(sw, join = StrokeJoin.Round))
            else {
                drawRect(Color(0x55FFFFFF), tl, sz)
                drawRect(Color.White, tl, sz, style = Stroke(1.5.dp.toPx(), pathEffect = PathEffect.dashPathEffect(floatArrayOf(10f, 8f))))
            }
        }
        "arrow" -> {
            val a = at(m.pts[0]); val b = at(m.pts[1])
            if (hypot(b.x - a.x, b.y - a.y) < 2) return
            val ang = atan2(b.y - a.y, b.x - a.x); val head = max(sw * 3.2f, 10f)
            drawLine(col, a, Offset(b.x - cos(ang) * head * 0.6f, b.y - sin(ang) * head * 0.6f), sw, cap = StrokeCap.Round)
            val tip = Path().apply {
                moveTo(b.x, b.y)
                lineTo(b.x - head * cos(ang - 0.45f), b.y - head * sin(ang - 0.45f))
                lineTo(b.x - head * cos(ang + 0.45f), b.y - head * sin(ang + 0.45f))
                close()
            }
            drawPath(tip, col)
        }
    }
}

@Composable
private fun Tabs(tab: EdTab, onTab: (EdTab) -> Unit) {
    Row(Modifier.fillMaxWidth().background(Palette.bg).padding(horizontal = 4.dp, vertical = 4.dp), horizontalArrangement = Arrangement.SpaceEvenly) {
        for (t in EdTab.entries) {
            val on = t == tab
            Column(
                Modifier.weight(1f).clip(RoundedCornerShape(10.dp)).clickable { onTab(t) }.padding(vertical = 6.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Icon(t.icon, null, tint = if (on) Palette.accent else Palette.muted, modifier = Modifier.size(22.dp))
                // Five labels share the width: they grow with the system text size only so far.
                val base = MaterialTheme.typography.labelSmall
                val scale = LocalDensity.current.fontScale
                Text(
                    t.title, style = base.copy(fontSize = base.fontSize * (min(scale, 1.3f) / scale)),
                    color = if (on) Palette.accent else Palette.muted, maxLines = 1,
                )
            }
        }
    }
}

@Composable
private fun Tile(label: String, icon: ImageVector?, on: Boolean, badge: Boolean = false, iconMod: Modifier = Modifier, onClick: () -> Unit) {
    Column(
        Modifier.widthIn(min = 64.dp).clip(RoundedCornerShape(12.dp)).clickable(onClick = onClick).padding(horizontal = 6.dp, vertical = 6.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(
            Modifier.size(46.dp).clip(CircleShape).background(if (on) Palette.accent else Palette.raised)
                .border(1.dp, if (badge && !on) Palette.accentDeep else Palette.line, CircleShape),
            contentAlignment = Alignment.Center,
        ) { if (icon != null) Icon(icon, null, tint = if (on) Palette.onAccent else Palette.text, modifier = iconMod.size(22.dp)) }
        Text(label, style = MaterialTheme.typography.labelSmall, color = if (on || badge) Palette.text else Palette.muted, maxLines = 1, modifier = Modifier.padding(top = 5.dp))
    }
}

@Composable
private fun ValueSlider(label: String, value: Float, range: ClosedFloatingPointRange<Float>, fmt: (Int) -> String, onChange: (Float) -> Unit, onDone: () -> Unit, onReset: (() -> Unit)? = null, inset: androidx.compose.ui.unit.Dp = 18.dp) {
    Column(Modifier.fillMaxWidth().padding(horizontal = inset)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(label, style = MaterialTheme.typography.titleSmall, color = Palette.text, modifier = Modifier.weight(1f))
            if (onReset != null) TextButton(onClick = onReset) { Text("Reset", color = Palette.accent, style = MaterialTheme.typography.labelLarge) }
            Text(fmt(value.roundToInt()), style = MaterialTheme.typography.titleSmall, color = Palette.muted, modifier = Modifier.widthIn(min = 44.dp), textAlign = TextAlign.End)
        }
        // The filled part runs from 0, so a slider that goes both ways shows 0 in the middle:
        // drawn here, under a slider whose own track is see-through.
        Box(contentAlignment = Alignment.Center) {
            Canvas(Modifier.fillMaxWidth().padding(horizontal = 10.dp).height(6.dp)) {
                val lo = range.start; val span = range.endInclusive - lo
                fun at(v: Float) = ((v - lo) / span).coerceIn(0f, 1f) * size.width
                val y = size.height / 2
                drawLine(Palette.raised2, Offset(0f, y), Offset(size.width, y), size.height, cap = StrokeCap.Round)
                val zero = at(0f.coerceIn(lo, range.endInclusive)); val v = at(value)
                if (abs(v - zero) > 0.5f) drawLine(Palette.accent, Offset(min(zero, v), y), Offset(max(zero, v), y), size.height, cap = StrokeCap.Round)
                if (lo < 0f) drawCircle(Palette.muted, 2.dp.toPx(), Offset(at(0f), y))
            }
            Slider(
                value = value, onValueChange = onChange, onValueChangeFinished = onDone, valueRange = range,
                colors = SliderDefaults.colors(
                    thumbColor = Palette.accent, activeTrackColor = Color.Transparent, inactiveTrackColor = Color.Transparent,
                    activeTickColor = Color.Transparent, inactiveTickColor = Color.Transparent,
                ),
            )
        }
    }
}

private fun signed(x: Int) = if (x > 0) "+$x" else "$x"

@Composable
private fun AdjustPanel(r: Recipe, selected: String, onSelect: (String) -> Unit, onChange: (Recipe) -> Unit, onDone: () -> Unit, onAuto: () -> Unit) {
    Column(Modifier.padding(top = 10.dp)) {
        val a = ADJUST.first { it.key == selected }
        val v = r.adj[a.key] ?: 0
        ValueSlider(
            a.name, v.toFloat(), a.lo.toFloat()..a.hi.toFloat(), ::signed,
            onChange = { x ->
                val n = x.roundToInt()
                onChange(r.copy(adj = if (n == 0) r.adj - a.key else r.adj + (a.key to n)))
            },
            onDone = onDone,
            onReset = if (v != 0) ({ onChange(r.copy(adj = r.adj - a.key)); onDone() }) else null,
        )
        Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 10.dp, vertical = 4.dp)) {
            Tile("Auto", Icons.Rounded.AutoFixHigh, false, onClick = onAuto)
            for (x in ADJUST) Tile(x.name, ADJ_ICON[x.key], x.key == selected, badge = (r.adj[x.key] ?: 0) != 0) { onSelect(x.key) }
            if (r.adj.isNotEmpty()) Tile("Reset all", Icons.Rounded.RestartAlt, false) { onChange(r.copy(adj = emptyMap())); onDone() }
        }
    }
}

@Composable
private fun FiltersPanel(s: Session, r: Recipe, onPick: (String) -> Unit) {
    // Each filter on a small square of the picture, as it is turned and cropped now.
    var thumbs by remember { mutableStateOf<Map<String, ImageBitmap>>(emptyMap()) }
    val key = r.copy(adj = emptyMap(), filter = "none", marks = emptyList())
    LaunchedEffect(key) {
        thumbs = withContext(Dispatchers.Default) {
            val p = s.preview(key, side = 240, edits = false)
            val side = min(p.width, p.height)
            val sq = Bitmap.createBitmap(p, (p.width - side) / 2, (p.height - side) / 2, side, side)
            val small = Bitmap.createScaledBitmap(sq, 132, 132, true)
            val (ow, _) = s.size(key)
            val px = ow.toFloat() / p.width
            FILTERS.keys.associateWith { id ->
                val c = small.copy(Bitmap.Config.ARGB_8888, true)
                develop(c, Recipe(filter = id), px)
                c.asImageBitmap()
            }
        }
    }
    Column(Modifier.padding(top = 12.dp)) {
        Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            for ((id, f) in FILTERS) {
                val on = r.filter == id
                Column(Modifier.width(76.dp).clickable { onPick(id) }, horizontalAlignment = Alignment.CenterHorizontally) {
                    Box(Modifier.size(72.dp).clip(RoundedCornerShape(12.dp)).background(Palette.raised).border(2.dp, if (on) Palette.accent else Color.Transparent, RoundedCornerShape(12.dp))) {
                        thumbs[id]?.let { Image(it, null, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize()) }
                    }
                    Text(f.name, style = MaterialTheme.typography.labelSmall, color = if (on) Palette.accent else Palette.muted, modifier = Modifier.padding(top = 5.dp), maxLines = 1)
                }
            }
        }
        Note("Filters add to your adjustments. Touch and hold the picture to see the original.")
    }
}

@Composable
private fun Note(text: String) {
    Text(text, style = MaterialTheme.typography.bodySmall, color = Palette.faint, modifier = Modifier.padding(horizontal = 18.dp, vertical = 10.dp))
}

@Composable
private fun CropPanel(r: Recipe, aspect: Float, onAspect: (Float) -> Unit, onChange: (Recipe) -> Unit, onCommit: () -> Unit, onDone: (Recipe) -> Unit) {
    Column(Modifier.verticalScroll(rememberScrollState()).padding(top = 8.dp)) {
        ValueSlider("Straighten", r.angle, -45f..45f, { "${signed(it)}°" }, onChange = { onChange(r.copy(angle = it.roundToInt().toFloat())) }, onDone = onCommit,
            onReset = if (r.angle != 0f) ({ onDone(r.copy(angle = 0f)) }) else null)
        Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 10.dp)) {
            Tile("Left", Icons.Rounded.RotateLeft, false) { onDone(turn(r, -1)) }
            Tile("Right", Icons.Rounded.RotateRight, false) { onDone(turn(r, 1)) }
            Tile("Flip", Icons.Rounded.Flip, r.flipX) { onDone(r.copy(flipX = !r.flipX)) }
            Tile("Flip ↕", Icons.Rounded.Flip, r.flipY, iconMod = Modifier.rotate(90f)) { onDone(r.copy(flipY = !r.flipY)) }
            val changed = r.rot != 0 || r.flipX || r.flipY || r.angle != 0f || r.crop != Crop()
            if (changed) Tile("Reset", Icons.Rounded.RestartAlt, false) { onAspect(0f); onDone(r.copy(rot = 0, flipX = false, flipY = false, angle = 0f, crop = Crop())) }
        }
        Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 14.dp, vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            for ((name, ratio) in RATIOS) Pill(name, aspect == ratio) { onAspect(ratio) }
        }
        Note("Drag the frame or its corners. Straightening zooms in just enough to keep the corners filled.")
    }
}

@Composable
private fun MarkupPanel(r: Recipe, tool: String, color: Int, width: Float, onTool: (String) -> Unit, onColor: (Int) -> Unit, onWidth: (Float) -> Unit, onClear: () -> Unit) {
    Column(Modifier.verticalScroll(rememberScrollState()).padding(top = 8.dp)) {
        Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 10.dp)) {
            for ((id, name, icon) in listOf(Triple("pen", "Pen", Icons.Rounded.Draw), Triple("rect", "Box", Icons.Rounded.CropSquare), Triple("arrow", "Arrow", Icons.Rounded.NorthEast), Triple("blur", "Hide", Icons.Rounded.GridOn))) {
                Tile(name, icon, tool == id) { onTool(id) }
            }
            if (r.marks.isNotEmpty()) Tile("Clear (${r.marks.size})", Icons.Rounded.RestartAlt, false, onClick = onClear)
        }
        if (tool != "blur") {
            Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                for (c in MARK_COLORS) {
                    Box(
                        Modifier.size(34.dp).clip(CircleShape).background(Color(c))
                            .border(if (c == color) 3.dp else 1.dp, if (c == color) Palette.accent else Palette.lineStrong, CircleShape)
                            .clickable { onColor(c) }
                            .semantics { contentDescription = "Colour" },
                    )
                }
            }
            ValueSlider("Thickness", width, 1f..30f, { "$it" }, onChange = { onWidth(it.roundToInt().toFloat()) }, onDone = {})
        }
        Note(if (tool == "blur") "Drag over faces, number plates or text to pixelate them." else "Draw on the picture with one finger.")
    }
}

@Composable
private fun AiPanel(s: Session, r: Recipe, onRun: (String, Int) -> Unit, onMix: (Float) -> Unit, onMixDone: () -> Unit) {
    val ctx = LocalContext.current
    var scale by remember { mutableIntStateOf(1) }
    val (w, h) = s.size(r)
    if (!Enhance.fits(w, h, scale)) scale = 1
    val cutout = remember { Cutout.available(ctx) }
    Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 14.dp, vertical = 10.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Card(Icons.Rounded.AutoFixHigh, "Enhance", "Cleans up noise and blur and restores edges and lettering, with Real-ESRGAN. Best on soft, small or noisy pictures; on sharp photos it can smooth fine texture, so use Strength after.") {
            val sizes = listOf(1 to "Same size", 2 to "×2", 4 to "×4")
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for ((sc, name) in sizes) if (Enhance.fits(w, h, sc)) Pill(name, scale == sc) { scale = sc }
            }
            val hidden = sizes.filter { !Enhance.fits(w, h, it.first) }.map { it.second }
            if (hidden.isNotEmpty()) {
                Text(
                    "${hidden.joinToString(" and ")} would be over %.0f MP, the most Tags makes on a phone. Crop first to enlarge it more.".format(Enhance.MAX_OUT / 1e6),
                    style = MaterialTheme.typography.bodySmall, color = Palette.faint, modifier = Modifier.padding(top = 6.dp),
                )
            }
            val plan = Enhance.plan(w, h, scale)
            Text(
                "%,d × %,d · about %s".format(w * scale, h * scale, seconds(plan.tiles * 0.35)),
                style = MaterialTheme.typography.bodySmall, color = Palette.muted, modifier = Modifier.padding(top = 8.dp),
            )
            Button(
                onClick = { onRun("enhance", scale) }, modifier = Modifier.padding(top = 8.dp),
                colors = ButtonDefaults.buttonColors(containerColor = Palette.accent, contentColor = Palette.onAccent),
            ) { Text("Enhance") }
            val b = s.bases[r.base]
            if (b.kind == "enhance" && b.from != null) {
                Spacer(Modifier.height(6.dp))
                ValueSlider("Strength", r.mix * 100, 0f..100f, { "$it%" }, onChange = { onMix(it / 100f) }, onDone = onMixDone, inset = 0.dp)
            }
        }
        if (cutout) {
            Card(Icons.Rounded.ContentCut, "Remove background", "Keeps the main subject on a transparent background. Saves as PNG.") {
                Text("Takes a few seconds.", style = MaterialTheme.typography.bodySmall, color = Palette.muted)
                OutlinedButton(onClick = { onRun("cutout", 1) }, modifier = Modifier.padding(top = 8.dp)) { Text("Remove background", color = Palette.accent) }
            }
        }
        if (!cutout) Text("Remove background is in the full APK, not this lite one.", style = MaterialTheme.typography.bodySmall, color = Palette.faint)
        Text("Runs on this phone only, nothing is uploaded. You can stop it at any time, and Undo undoes it.", style = MaterialTheme.typography.bodySmall, color = Palette.faint)
    }
}

@Composable
private fun Card(icon: ImageVector, title: String, sub: String, content: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(Palette.surface).border(1.dp, Palette.line, RoundedCornerShape(16.dp)).padding(14.dp)) {
        Row(verticalAlignment = Alignment.Top) {
            Icon(icon, null, tint = Palette.accent, modifier = Modifier.padding(top = 2.dp).size(22.dp))
            Column(Modifier.padding(start = 10.dp)) {
                Text(title, style = MaterialTheme.typography.titleSmall, color = Palette.text)
                Text(sub, style = MaterialTheme.typography.bodySmall, color = Palette.muted, modifier = Modifier.padding(top = 2.dp, bottom = 10.dp))
            }
        }
        content()
    }
}

@Composable
private fun BusyOverlay(b: Busy) {
    var tick by remember { mutableIntStateOf(0) }
    val t0 = remember(b) { System.currentTimeMillis() }
    LaunchedEffect(b) { while (true) { delay(400); tick++ } }
    Box(Modifier.fillMaxSize().background(Color(0xCC000000)).pointerInput(Unit) { detectTapGestures { } }, contentAlignment = Alignment.Center) {
        Column(Modifier.widthIn(max = 320.dp).padding(28.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Text(b.title, style = MaterialTheme.typography.titleMedium, color = Color.White, textAlign = TextAlign.Center)
            Spacer(Modifier.height(14.dp))
            val job = b.job
            val secs = remember(tick) { (System.currentTimeMillis() - t0) / 1000.0 }
            if (job != null && b.progress && job.total > 1) {
                val f = job.done.toFloat() / job.total
                LinearProgressIndicator(progress = { f }, color = Palette.accent, trackColor = Palette.raised2, modifier = Modifier.fillMaxWidth())
                val left = if (f > 0.03f) secs / f * (1 - f) else null
                Text(
                    "${(f * 100).roundToInt()}% · ${seconds(secs)} so far" + (left?.let { " · about ${seconds(max(1.0, it))} left" } ?: ""),
                    style = MaterialTheme.typography.bodySmall, color = Palette.muted, modifier = Modifier.padding(top = 8.dp),
                )
            } else {
                LinearProgressIndicator(color = Palette.accent, trackColor = Palette.raised2, modifier = Modifier.fillMaxWidth())
                Text("${seconds(secs)} so far", style = MaterialTheme.typography.bodySmall, color = Palette.muted, modifier = Modifier.padding(top = 8.dp))
            }
            if (job != null) {
                var stopping by remember(b) { mutableStateOf(false) }
                OutlinedButton(onClick = { stopping = true; job.stop() }, enabled = !stopping, modifier = Modifier.padding(top = 16.dp)) {
                    Text(if (stopping) "Stopping…" else "Stop", color = Color.White)
                }
            }
        }
    }
}
