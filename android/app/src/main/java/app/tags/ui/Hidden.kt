package app.tags.ui

import app.tags.TagsApp

import android.net.Uri
import android.widget.Toast
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import app.tags.data.Item
import app.tags.hidden.Stego
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private val METHODS = mapOf(
    "structure" to "File structure", "metadata" to "Metadata", "polyglot" to "Two formats in one",
    "chi-square" to "Chi-square test", "rs-spa-ws" to "RS · SPA · WS", "palette" to "Palette", "message" to "Read out",
    "jsteg" to "JSteg test", "f5" to "F5 calibration", "jpeg" to "JPEG", "audio" to "Sound", "frames" to "Video frames",
)

/** "Check for hidden content": runs the detector on one item and lists what it found, with
 *  Save for anything that can be read out (saved to Download/Tags). */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun HiddenSheet(item: Item, onDismiss: () -> Unit) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    var report by remember(item.id) { mutableStateOf<Stego.Report?>(null) }
    var error by remember(item.id) { mutableStateOf("") }
    LaunchedEffect(item.id) {
        runCatching {
            withContext(Dispatchers.Default) {
                Stego.check(ctx, Uri.parse(item.uri)).also {
                    // Kept, so hidden:yes and Settings › Hidden content count it.
                    TagsApp.get(ctx).db.saveHidden(item.id, it.likelihood, it.verdict, Stego.VERSION)
                }
            }
        }
            .onSuccess { report = it }
            .onFailure { error = it.message ?: "The check didn't work." }
    }
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true), containerColor = Palette.surface) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 18.dp).padding(bottom = 28.dp)) {
            Text("Hidden-content check", style = MaterialTheme.typography.titleMedium)
            Spacer(Modifier.height(12.dp))
            val r = report
            when {
                error.isNotEmpty() -> Text(error, color = Palette.muted, style = MaterialTheme.typography.bodyMedium)
                r == null -> Row(verticalAlignment = Alignment.CenterVertically) {
                    CircularProgressIndicator(Modifier.size(20.dp), color = Palette.accent, strokeWidth = 2.5.dp)
                    Text("Reading the ${if (item.video) "video" else "picture"}…", color = Palette.muted, modifier = Modifier.padding(start = 12.dp))
                }
                else -> {
                    val tone = when {
                        r.likelihood >= 0.85 -> Color(0xFFE5484D)
                        r.likelihood >= 0.5 -> Color(0xFFF0A04B)
                        r.likelihood >= 0.2 -> Palette.accent
                        else -> Color(0xFF5BB98B)
                    }
                    Text(r.verdict, style = MaterialTheme.typography.titleLarge, color = tone)
                    Text("${(r.likelihood * 100).toInt()}% likely something is hidden · ${r.kind}", style = MaterialTheme.typography.bodySmall, color = Palette.muted)
                    Spacer(Modifier.height(8.dp))
                    LinearProgressIndicator(
                        progress = { r.likelihood.toFloat().coerceIn(0.02f, 1f) }, color = tone, trackColor = Palette.raised2,
                        modifier = Modifier.fillMaxWidth().height(6.dp).clip(RoundedCornerShape(3.dp)),
                    )
                    Spacer(Modifier.height(14.dp))
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        for (f in r.findings) FindingCard(f) {
                            scope.launch {
                                val msg = runCatching { withContext(Dispatchers.IO) { Stego.save(ctx, Uri.parse(item.uri), f) } }
                                    .fold({ "Saved “$it” in Download/Tags" }, { it.message ?: "Couldn't save it." })
                                Toast.makeText(ctx, msg, Toast.LENGTH_LONG).show()
                            }
                        }
                    }
                    Spacer(Modifier.height(14.dp))
                    Text("Checked ${r.scanned}. The file was only read, never changed. ${r.limits}", style = MaterialTheme.typography.bodySmall, color = Palette.faint)
                }
            }
        }
    }
}

@Composable
private fun FindingCard(f: Stego.Finding, onSave: () -> Unit) {
    val dot = when (f.level) { "alert" -> Color(0xFFE5484D); "warning" -> Color(0xFFF0A04B); else -> Palette.faint }
    Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(Palette.raised).padding(12.dp)) {
        Box(Modifier.padding(top = 6.dp).size(8.dp).clip(RoundedCornerShape(4.dp)).background(dot))
        Spacer(Modifier.width(10.dp))
        Column(Modifier.weight(1f)) {
            Text(f.title, style = MaterialTheme.typography.titleSmall)
            val facts = buildList {
                add(METHODS[f.method] ?: f.method)
                if (f.level != "info") {
                    f.payload?.let { p ->
                        add(if (f.unit == "bytes") "about ${sizeText(p.toLong())}" else "about ${"%.0f".format(p * 100)}% of the ${f.unit.removePrefix("share of the ").removePrefix("share of ")}")
                    }
                    f.falseAlarms?.let { add(if (it == 0.0) "no false alarms on the test set" else "${"%.1f".format(it * 100)}% false alarms on the test set") }
                }
            }
            Text(facts.joinToString(" · "), style = MaterialTheme.typography.labelSmall, color = Palette.muted, modifier = Modifier.padding(top = 2.dp))
            Text(f.detail, style = MaterialTheme.typography.bodySmall, color = Palette.muted, modifier = Modifier.padding(top = 4.dp))
            if (f.extractable) TextButton(onClick = onSave, modifier = Modifier.padding(top = 2.dp)) { Text("Save what's hidden", color = Palette.accent) }
        }
    }
}

private fun sizeText(b: Long): String = when {
    b < 1000 -> "$b bytes"
    b < 1_000_000 -> "%.0f KB".format(b / 1000.0)
    else -> "%.1f MB".format(b / 1_000_000.0)
}
