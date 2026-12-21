package app.tags.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.tags.FaceCrop
import app.tags.Thumb
import app.tags.data.Item
import app.tags.index.Progress
import androidx.compose.material.icons.rounded.BrokenImage
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.runtime.mutableStateOf
import coil3.compose.AsyncImage
import kotlin.math.roundToInt
import coil3.request.ImageRequest
import coil3.request.transformations

@Composable
fun ThumbImage(item: Item, modifier: Modifier = Modifier, side: Int = 320) {
    var broken by remember(item.id) { mutableStateOf(false) }
    Box(modifier.background(Palette.raised), contentAlignment = Alignment.Center) {
        AsyncImage(
            model = Thumb(item.uri, side),
            contentDescription = null,
            contentScale = ContentScale.Crop,
            modifier = Modifier.fillMaxSize(),
            onError = { broken = true },
            onSuccess = { broken = false },
        )
        // A file that can't be decoded: say so instead of an empty square.
        if (broken) Icon(Icons.Rounded.BrokenImage, "Can't be opened", tint = Palette.faint, modifier = Modifier.size(28.dp))
    }
}

@Composable
fun Tile(item: Item, onClick: () -> Unit) {
    Box(
        Modifier
            .aspectRatio(1f)
            .clickable(onClick = onClick),
    ) {
        ThumbImage(item, Modifier.fillMaxSize())
        if (item.video) {
            Box(
                Modifier
                    .align(Alignment.BottomStart)
                    .fillMaxWidth()
                    .background(Brush.verticalGradient(listOf(Color.Transparent, Color(0x99000000))))
                    .padding(horizontal = 5.dp, vertical = 3.dp),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(Icons.Rounded.PlayArrow, null, tint = Color.White, modifier = Modifier.size(13.dp))
                    Text(duration(item.duration), color = Color.White, fontSize = 11.sp, fontWeight = FontWeight.Medium)
                }
            }
        }
    }
}

/** "1 photo", "2,048 photos". */
fun count(n: Int, one: String, many: String = one + "s"): String = "%,d %s".format(n, if (n == 1) one else many)

fun duration(ms: Long): String {
    val s = ms / 1000
    return if (s >= 3600) "%d:%02d:%02d".format(s / 3600, s / 60 % 60, s % 60) else "%d:%02d".format(s / 60, s % 60)
}

/**
 * [columns] across a phone held upright (the grid size setting); wider screens (landscape, tablets,
 * foldables) keep tiles about the same size and fit more of them.
 */
private class PhoneColumns(private val columns: Int) : GridCells {
    override fun Density.calculateCrossAxisCellSizes(availableSize: Int, spacing: Int): List<Int> {
        val tile = 400.dp.toPx() / columns
        val n = maxOf(columns, (availableSize / tile).roundToInt())
        val room = availableSize - spacing * (n - 1)
        val each = room / n
        return List(n) { if (it < room % n) each + 1 else each }
    }
    override fun equals(other: Any?) = other is PhoneColumns && other.columns == columns
    override fun hashCode() = columns
}

/** A photo grid, optionally in sections with headings, with an optional header on top. */
@Composable
fun MediaGrid(
    sections: List<Section>,
    columns: Int,
    onOpen: (List<Item>, Int) -> Unit,
    modifier: Modifier = Modifier,
    state: LazyGridState = rememberLazyGridState(),
    contentPadding: PaddingValues = PaddingValues(0.dp),
    header: (@Composable () -> Unit)? = null,
) {
    val flat = remember(sections) { sections.flatMap { it.items } }
    val starts = remember(sections) {
        var n = 0
        sections.map { s -> n.also { n += s.items.size } }
    }
    LazyVerticalGrid(
        columns = PhoneColumns(columns),
        state = state,
        modifier = modifier,
        contentPadding = contentPadding,
        horizontalArrangement = Arrangement.spacedBy(2.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        if (header != null) item(span = { GridItemSpan(maxLineSpan) }, key = "header", contentType = "header") { header() }
        sections.forEachIndexed { si, s ->
            if (s.title.isNotEmpty()) {
                item(span = { GridItemSpan(maxLineSpan) }, key = "s$si:${s.title}", contentType = "title") {
                    Text(
                        s.title,
                        style = MaterialTheme.typography.titleMedium,
                        modifier = Modifier.padding(start = 14.dp, end = 14.dp, top = 18.dp, bottom = 8.dp),
                    )
                }
            }
            val base = starts[si]
            items(s.items.size, key = { s.items[it].id }, contentType = { "tile" }) { i ->
                Tile(s.items[i]) { onOpen(flat, base + i) }
            }
        }
    }
}

@Composable
fun FaceAvatar(cover: Item?, box: FloatArray?, size: Dp, modifier: Modifier = Modifier) {
    val ctx = LocalContext.current
    Box(
        modifier
            .size(size)
            .clip(CircleShape)
            .background(Palette.raised2),
        contentAlignment = Alignment.Center,
    ) {
        if (cover != null && box != null) {
            AsyncImage(
                model = ImageRequest.Builder(ctx).data(cover.uri).size(1024).transformations(FaceCrop(box)).build(),
                contentDescription = null,
                contentScale = ContentScale.Crop,
                modifier = Modifier.fillMaxSize(),
            )
        } else {
            Icon(Icons.Rounded.Person, null, tint = Palette.faint, modifier = Modifier.size(size / 2))
        }
    }
}

/** Indexing at a glance: what's happening and how much is left. */
@Composable
fun StatusCard(p: Progress, total: Int, analysed: Int, paused: Boolean, onClick: () -> Unit) {
    if (total == 0 && !p.busy) return
    val left = p.toTag + p.toRead
    if (!p.busy && p.phase != Progress.Phase.Waiting && !paused && analysed >= total && left == 0) return
    val title = when {
        paused -> "Indexing paused"
        p.phase == Progress.Phase.Scanning -> "Looking for photos"
        p.phase == Progress.Phase.Tagging -> "Tagging your photos"
        p.phase == Progress.Phase.Reading -> "Reading text in pictures"
        p.phase == Progress.Phase.Checking -> "Checking for hidden content"
        p.phase == Progress.Phase.Waiting -> p.note.ifEmpty { "Waiting" }
        else -> "Waiting to index"
    }
    val detail = when {
        p.phase == Progress.Phase.Tagging || p.phase == Progress.Phase.Reading ->
            buildString {
                append("%,d to tag".format(p.toTag))
                if (p.toRead > 0) append(" · %,d to read".format(p.toRead))
                eta(p)?.let { append(" · about $it left") }
            }
        p.phase == Progress.Phase.Checking -> "%,d to check · reads each file once".format(p.toCheck)
        else -> "%,d of %,d analysed".format(analysed, total)
    }
    val fraction = if (total > 0) ((total * 2 - (if (p.busy) left else (total - analysed) * 2)).toFloat() / (total * 2)).coerceIn(0f, 1f) else 0f
    Column(
        Modifier
            .padding(horizontal = 12.dp, vertical = 6.dp)
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .background(Palette.surface)
            .border(1.dp, Palette.line, RoundedCornerShape(14.dp))
            .clickable(onClick = onClick)
            .padding(horizontal = 14.dp, vertical = 12.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(title, style = MaterialTheme.typography.titleSmall)
                Text(detail, style = MaterialTheme.typography.bodySmall, color = Palette.muted, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            Icon(if (paused) Icons.Rounded.PlayArrow else Icons.Rounded.Pause, null, tint = Palette.muted, modifier = Modifier.size(20.dp))
        }
        Spacer(Modifier.height(10.dp))
        LinearProgressIndicator(
            progress = { fraction },
            modifier = Modifier.fillMaxWidth().height(3.dp).clip(CircleShape),
            color = Palette.accent,
            trackColor = Palette.raised2,
            drawStopIndicator = {},
        )
    }
}

private fun eta(p: Progress): String? {
    val elapsed = System.currentTimeMillis() - p.startedAt
    if (p.doneThisRun < 8 || elapsed < 20_000) return null
    val per = elapsed.toDouble() / p.doneThisRun
    // Reading text is quicker than tagging; count it as a third of a tagging.
    val ms = per * (p.toTag + p.toRead / 3.0)
    val min = (ms / 60_000).toInt()
    return when {
        min < 1 -> "a minute"
        min < 60 -> "$min min"
        else -> "%.1f h".format(min / 60.0)
    }
}

@Composable
fun Empty(title: String, body: String, modifier: Modifier = Modifier) {
    Column(
        modifier.fillMaxWidth().padding(horizontal = 32.dp, vertical = 48.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(title, style = MaterialTheme.typography.titleMedium)
        Spacer(Modifier.height(6.dp))
        Text(body, style = MaterialTheme.typography.bodyMedium, color = Palette.muted, textAlign = androidx.compose.ui.text.style.TextAlign.Center)
    }
}

@Composable
fun Pill(text: String, selected: Boolean = false, modifier: Modifier = Modifier, onClick: () -> Unit) {
    Box(
        modifier
            .clip(CircleShape)
            .background(if (selected) Palette.accent else Palette.raised)
            .border(1.dp, if (selected) Palette.accent else Palette.line, CircleShape)
            .clickable(onClick = onClick)
            .padding(horizontal = 13.dp, vertical = 7.dp),
    ) {
        Text(text, style = MaterialTheme.typography.labelLarge, color = if (selected) Palette.onAccent else Palette.text, maxLines = 1)
    }
}

@Composable
fun SectionTitle(text: String, modifier: Modifier = Modifier, inset: androidx.compose.ui.unit.Dp = 16.dp) {
    Text(
        text.uppercase(),
        style = MaterialTheme.typography.labelSmall,
        color = Palette.faint,
        modifier = modifier.padding(start = inset, end = inset, top = 22.dp, bottom = 10.dp),
    )
}
