package app.tags.ui

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.widget.MediaController
import android.widget.Toast
import android.widget.VideoView
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.Place
import androidx.compose.material.icons.rounded.Movie
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Share
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChanged
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import app.tags.Thumb
import app.tags.TagsApp
import app.tags.data.Detail
import app.tags.data.Item
import androidx.compose.material.icons.rounded.BrokenImage
import androidx.compose.ui.text.style.TextAlign
import coil3.compose.AsyncImage
import coil3.request.ImageRequest
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.text.DateFormat
import java.util.Date
import kotlin.math.max

@OptIn(ExperimentalFoundationApi::class)
@Composable
fun Viewer(
    model: Model,
    items: List<Item>,
    start: Int,
    onBack: () -> Unit,
    onTag: (String) -> Unit,
    onPerson: (Long) -> Unit,
    onEdit: (Item) -> Unit = {},
    onMakeVideo: (Item) -> Unit = {},
) {
    if (items.isEmpty()) { LaunchedEffect(Unit) { onBack() }; return }
    val pager = rememberPagerState(initialPage = start.coerceIn(0, items.size - 1)) { items.size }
    var chrome by remember { mutableStateOf(true) }
    var zoomed by remember { mutableStateOf(false) }
    var info by remember { mutableStateOf(false) }
    var hidden by remember { mutableStateOf(false) }
    val ctx = LocalContext.current
    val current = items[pager.currentPage.coerceIn(0, items.size - 1)]
    Box(Modifier.fillMaxSize().background(Palette.stage)) {
        HorizontalPager(
            state = pager,
            userScrollEnabled = !zoomed,
            beyondViewportPageCount = 1,
            key = { items[it].id },
            modifier = Modifier.fillMaxSize().pointerInput(zoomed) {
                // Swipe up for the details, down to close (not while zoomed in: that pans).
                if (zoomed) return@pointerInput
                var dy = 0f
                detectVerticalDragGestures(
                    onDragStart = { dy = 0f },
                    onDragEnd = {
                        if (dy < -80.dp.toPx()) info = true
                        else if (dy > 120.dp.toPx()) onBack()
                    },
                ) { change, d -> dy += d; change.consume() }
            },
        ) { page ->
            val item = items[page]
            if (item.video) {
                VideoPage(item) { chrome = !chrome }
            } else {
                Zoomable(onTap = { chrome = !chrome }, onZoom = { if (page == pager.currentPage) zoomed = it }) {
                    var broken by remember(item.id) { mutableStateOf(false) }
                    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                        AsyncImage(model = Thumb(item.uri, 640), contentDescription = null, contentScale = ContentScale.Fit, modifier = Modifier.fillMaxSize())
                        AsyncImage(
                            model = ImageRequest.Builder(ctx).data(item.uri).size(2560).build(),
                            contentDescription = null, contentScale = ContentScale.Fit, modifier = Modifier.fillMaxSize(),
                            onError = { broken = true },
                            onSuccess = { broken = false },
                        )
                        if (broken) {
                            Column(Modifier.padding(32.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                                Icon(Icons.Rounded.BrokenImage, null, tint = Palette.faint, modifier = Modifier.size(48.dp))
                                Spacer(Modifier.height(12.dp))
                                Text("This picture can't be opened", style = MaterialTheme.typography.titleMedium, color = Color.White)
                                Spacer(Modifier.height(4.dp))
                                Text(
                                    "The file may be damaged or only partly copied. Its name and folder are in Info.",
                                    style = MaterialTheme.typography.bodyMedium, color = Palette.muted, textAlign = TextAlign.Center,
                                )
                            }
                        }
                    }
                }
            }
        }
        if (chrome) {
            Row(
                Modifier.fillMaxWidth()
                    .background(Brush.verticalGradient(listOf(Color(0xB3000000), Color.Transparent)))
                    .statusBarsPadding().padding(horizontal = 4.dp, vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Rounded.ArrowBack, "Back", tint = Color.White) }
                Column(Modifier.weight(1f)) {
                    Text(dateLine(current.taken), style = MaterialTheme.typography.titleSmall, color = Color.White, maxLines = 1)
                    Text("${pager.currentPage + 1} of ${items.size}", style = MaterialTheme.typography.labelSmall, color = Color(0xB3FFFFFF))
                }
                IconButton(onClick = { onEdit(current) }) { Icon(Icons.Rounded.Tune, if (current.video) "Edit video" else "Edit", tint = Color.White) }
                IconButton(onClick = { share(ctx, current) }) { Icon(Icons.Rounded.Share, "Share", tint = Color.White) }
                IconButton(onClick = { openWith(ctx, current) }) { Icon(Icons.AutoMirrored.Rounded.OpenInNew, "Open in another app", tint = Color.White) }
            }
            Box(
                Modifier.align(Alignment.BottomCenter).fillMaxWidth()
                    .background(Brush.verticalGradient(listOf(Color.Transparent, Color(0xB3000000))))
                    .navigationBarsPadding().padding(16.dp),
            ) {
                Row(
                    Modifier.align(Alignment.Center).clip(CircleShape).background(Color(0x33FFFFFF))
                        .clickable { info = true }.padding(horizontal = 16.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(Icons.Rounded.Info, null, tint = Color.White, modifier = Modifier.size(18.dp))
                    Spacer(Modifier.width(8.dp))
                    Text("Tags, people and text", style = MaterialTheme.typography.labelLarge, color = Color.White)
                }
            }
        }
    }
    if (info) InfoSheet(
        model, current, onDismiss = { info = false }, onTag = { info = false; onTag(it) }, onPerson = { info = false; onPerson(it) },
        onHidden = { info = false; hidden = true },
        onMakeVideo = { info = false; onMakeVideo(current) },
    )
    if (hidden) HiddenSheet(current) { hidden = false }
}

private fun dateLine(t: Long): String =
    if (t <= 0) "Undated" else DateFormat.getDateTimeInstance(DateFormat.MEDIUM, DateFormat.SHORT).format(Date(t))

private fun share(ctx: Context, item: Item) {
    val i = Intent(Intent.ACTION_SEND).apply {
        type = if (item.video) "video/*" else "image/*"
        putExtra(Intent.EXTRA_STREAM, Uri.parse(item.uri))
        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    }
    ctx.startActivity(Intent.createChooser(i, null))
}

private fun openWith(ctx: Context, item: Item) {
    val i = Intent(Intent.ACTION_VIEW).apply {
        setDataAndType(Uri.parse(item.uri), if (item.video) "video/*" else "image/*")
        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    }
    runCatching { ctx.startActivity(Intent.createChooser(i, null)) }
}

/** Pinch and double-tap to zoom; one finger pans only while zoomed in, so swiping still
 *  moves between pictures. */
@Composable
private fun Zoomable(onTap: () -> Unit, onZoom: (Boolean) -> Unit, content: @Composable () -> Unit) {
    var scale by remember { mutableFloatStateOf(1f) }
    var offset by remember { mutableStateOf(Offset.Zero) }
    var size by remember { mutableStateOf(IntSize.Zero) }
    fun clamp(o: Offset, s: Float): Offset {
        val mx = size.width * (s - 1) / 2; val my = size.height * (s - 1) / 2
        return Offset(o.x.coerceIn(-mx, mx), o.y.coerceIn(-my, my))
    }
    fun set(s: Float, o: Offset) {
        scale = s; offset = clamp(o, s); onZoom(s > 1.01f)
    }
    Box(
        Modifier.fillMaxSize()
            .onSizeChanged { size = it }
            .pointerInput(Unit) {
                detectTapGestures(
                    onTap = { onTap() },
                    onDoubleTap = { p ->
                        if (scale > 1.01f) set(1f, Offset.Zero)
                        else {
                            val c = Offset(size.width / 2f, size.height / 2f)
                            set(2.5f, (c - p) * 1.5f)
                        }
                    },
                )
            }
            .pointerInput(Unit) {
                awaitEachGesture {
                    awaitFirstDown(requireUnconsumed = false)
                    do {
                        val event = awaitPointerEvent()
                        val fingers = event.changes.count { it.pressed }
                        if (fingers > 1 || scale > 1.01f) {
                            val zoom = event.calculateZoom()
                            val pan = event.calculatePan()
                            val centroid = event.calculateCentroid(useCurrent = true)
                            val ns = (scale * zoom).coerceIn(1f, 8f)
                            val c = centroid - Offset(size.width / 2f, size.height / 2f)
                            val o = c - (c - offset) * (ns / scale) + pan
                            set(ns, if (ns <= 1f) Offset.Zero else o)
                            event.changes.forEach { if (it.positionChanged()) it.consume() }
                        }
                    } while (event.changes.any { it.pressed })
                }
            }
            .graphicsLayer {
                scaleX = scale; scaleY = scale
                translationX = offset.x; translationY = offset.y
            },
    ) { content() }
}

@Composable
private fun VideoPage(item: Item, onTap: () -> Unit) {
    var playing by remember(item.id) { mutableStateOf(false) }
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        if (playing) {
            AndroidView(
                factory = { c ->
                    VideoView(c).apply {
                        val mc = MediaController(c)
                        mc.setAnchorView(this)
                        setMediaController(mc)
                        setVideoURI(Uri.parse(item.uri))
                        setOnPreparedListener { start() }
                    }
                },
                onRelease = { it.stopPlayback() },
                modifier = Modifier.fillMaxWidth(),
            )
        } else {
            AsyncImage(
                model = Thumb(item.uri, 640), contentDescription = null, contentScale = ContentScale.Fit,
                modifier = Modifier.fillMaxSize().pointerInput(Unit) { detectTapGestures(onTap = { onTap() }) },
            )
            Box(
                Modifier.size(72.dp).clip(CircleShape).background(Color(0x99000000)).clickable { playing = true },
                contentAlignment = Alignment.Center,
            ) { Icon(Icons.Rounded.PlayArrow, "Play", tint = Color.White, modifier = Modifier.size(42.dp)) }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
private fun InfoSheet(model: Model, item: Item, onDismiss: () -> Unit, onTag: (String) -> Unit, onPerson: (Long) -> Unit, onHidden: () -> Unit, onMakeVideo: () -> Unit) {
    val ctx = LocalContext.current
    val db = TagsApp.get(ctx).db
    val scope = rememberCoroutineScope()
    var detail by remember(item.id) { mutableStateOf<Detail?>(null) }
    var version by remember { mutableIntStateOf(0) }
    var editing by remember { mutableStateOf(false) }
    var adding by remember { mutableStateOf("") }
    LaunchedEffect(item.id, version) { detail = withContext(Dispatchers.IO) { db.detail(item.id) } }
    fun change(block: () -> Unit) {
        scope.launch {
            withContext(Dispatchers.IO) { block() }
            version++
            model.edited()
        }
    }
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = false), containerColor = Palette.surface) {
        val d = detail
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 18.dp).padding(bottom = 28.dp)) {
            Text(dateLine(item.taken), style = MaterialTheme.typography.titleMedium)
            if (d != null) {
                Text(
                    listOfNotNull(
                        d.name.takeIf { it.isNotEmpty() },
                        d.folder.takeIf { it.isNotEmpty() },
                        if (item.width > 0) "${item.width} × ${item.height}" else null,
                        size(d.size),
                    ).joinToString(" · "),
                    style = MaterialTheme.typography.bodySmall, color = Palette.muted, maxLines = 2, overflow = TextOverflow.Ellipsis,
                )
                if (d.place.isNotEmpty()) {
                    Row(Modifier.padding(top = 10.dp), verticalAlignment = Alignment.CenterVertically) {
                        Icon(Icons.Rounded.Place, null, tint = Palette.accentDeep, modifier = Modifier.size(16.dp))
                        Text(d.place, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(start = 6.dp))
                    }
                }
                if (!d.analysed) {
                    Text("Tags hasn't looked at this one yet. It will soon.", style = MaterialTheme.typography.bodyMedium, color = Palette.muted, modifier = Modifier.padding(top = 16.dp))
                } else if (d.error.isNotEmpty()) {
                    Text("Tags couldn't analyse this ${if (d.item.video) "video" else "picture"}: ${plainError(d.error)}", style = MaterialTheme.typography.bodySmall, color = Palette.faint, modifier = Modifier.padding(top = 16.dp))
                }
                val people = d.faces.filter { it.person > 0 }.distinctBy { it.person }
                if (people.isNotEmpty()) {
                    SectionTitle("People", inset = 0.dp)
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        for (f in people) {
                            Column(Modifier.clickable { onPerson(f.person) }, horizontalAlignment = Alignment.CenterHorizontally) {
                                FaceAvatar(item, f.box, 56.dp)
                                Text(f.name.ifEmpty { "Add name" }, style = MaterialTheme.typography.labelMedium, color = if (f.name.isEmpty()) Palette.faint else Palette.text, modifier = Modifier.padding(top = 4.dp))
                            }
                        }
                    }
                }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    SectionTitle("Tags", Modifier.weight(1f), inset = 0.dp)
                    TextButton(onClick = { editing = !editing }) { Text(if (editing) "Done" else "Edit", color = Palette.accent) }
                }
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    for (t in d.tags.distinctBy { it.name }) {
                        Row(
                            Modifier.clip(CircleShape).background(if (t.source == "user") Palette.raised2 else Palette.raised)
                                .border(1.dp, Palette.line, CircleShape)
                                .clickable { if (editing) change { db.removeTag(item.id, t.name) } else onTag(t.name) }
                                .padding(start = 12.dp, end = if (editing) 8.dp else 12.dp, top = 7.dp, bottom = 7.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text(t.name, style = MaterialTheme.typography.labelLarge)
                            if (editing) Icon(Icons.Rounded.Close, "Remove", tint = Palette.muted, modifier = Modifier.padding(start = 4.dp).size(15.dp))
                        }
                    }
                    if (d.tags.isEmpty() && d.analysed) Text("No tags", color = Palette.faint, style = MaterialTheme.typography.bodyMedium)
                }
                if (editing) {
                    // The keyboard's Done key adds the tag too, and keeps the field open for another.
                    val add = { val n = adding; adding = ""; if (n.isNotBlank()) change { db.addTag(item.id, n) } }
                    Row(Modifier.padding(top = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                        OutlinedTextField(
                            value = adding, onValueChange = { adding = it }, singleLine = true, placeholder = { Text("Add a tag") },
                            modifier = Modifier.weight(1f),
                            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done, capitalization = KeyboardCapitalization.None),
                            keyboardActions = KeyboardActions(onDone = { add() }),
                            colors = OutlinedTextFieldDefaults.colors(focusedBorderColor = Palette.accent, cursorColor = Palette.accent),
                        )
                        IconButton(onClick = { add() }) {
                            Icon(Icons.Rounded.Add, "Add", tint = Palette.accent)
                        }
                    }
                }
                if (d.text.isNotBlank()) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        SectionTitle("Text in the picture", Modifier.weight(1f), inset = 0.dp)
                        TextButton(onClick = {
                            ctx.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("Text", d.text))
                            Toast.makeText(ctx, "Text copied", Toast.LENGTH_SHORT).show()
                        }) {
                            Icon(Icons.Rounded.ContentCopy, null, tint = Palette.accent, modifier = Modifier.size(16.dp))
                            Text("Copy", color = Palette.accent, modifier = Modifier.padding(start = 6.dp))
                        }
                    }
                    SelectionContainer {
                        Text(
                            d.text, style = MaterialTheme.typography.bodyMedium, color = Palette.text,
                            modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(Palette.raised).padding(12.dp),
                        )
                    }
                }
                val colors = remember(d) { db.colorsOf(item.id) }
                if (colors.isNotEmpty()) {
                    SectionTitle("Colours", inset = 0.dp)
                    Text(colors.joinToString(" · "), style = MaterialTheme.typography.bodyMedium, color = Palette.muted)
                }
                Row(
                    Modifier.padding(top = 18.dp).fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(Palette.raised)
                        .clickable { onHidden() }.padding(horizontal = 14.dp, vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(Icons.Rounded.Search, null, tint = Palette.accent, modifier = Modifier.size(18.dp))
                    Column(Modifier.padding(start = 12.dp)) {
                        Text("Check for hidden content", style = MaterialTheme.typography.titleSmall)
                        Text("Files or messages tucked inside this ${if (item.video) "video" else "picture"}", style = MaterialTheme.typography.bodySmall, color = Palette.muted)
                    }
                }
                if (!item.video) Row(
                    Modifier.padding(top = 8.dp).fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(Palette.raised)
                        .clickable { onMakeVideo() }.padding(horizontal = 14.dp, vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(Icons.Rounded.Movie, null, tint = Palette.accent, modifier = Modifier.size(18.dp))
                    Column(Modifier.padding(start = 12.dp)) {
                        Text("Make a video", style = MaterialTheme.typography.titleSmall)
                        Text("Start with this picture, then add more photos and clips", style = MaterialTheme.typography.bodySmall, color = Palette.muted)
                    }
                }
            }
            Spacer(Modifier.height(12.dp))
        }
    }
}

private fun size(b: Long): String = when {
    b <= 0 -> ""
    b < 1_000_000 -> "%.0f KB".format(max(b / 1000.0, 1.0))
    else -> "%.1f MB".format(b / 1_000_000.0)
}

/** What went wrong, in words: decoders only say things like "getPixels failed with error invalid input". */
private fun plainError(e: String): String {
    val l = e.lowercase()
    return when {
        listOf("decode", "getpixels", "invalid input", "unimplemented", "no frames", "bitmap").any { it in l } ->
            "the file looks damaged or incomplete, or is in a format this phone can't read."
        "permission" in l || "security" in l -> "Tags isn't allowed to read it."
        "no such file" in l || "filenotfound" in l || "enoent" in l -> "the file has gone."
        "memory" in l -> "it's too big for this phone's memory."
        else -> e
    }
}
