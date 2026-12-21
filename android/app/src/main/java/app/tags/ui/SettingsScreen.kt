package app.tags.ui

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import app.tags.CompactUpdate
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import app.tags.BuildConfig
import app.tags.TagsApp
import app.tags.hidden.Stego
import app.tags.index.IndexWorker
import app.tags.index.Indexer
import app.tags.index.Progress
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

@Composable
fun SettingsScreen(model: Model, onBack: () -> Unit, onShowFlagged: () -> Unit = {}) {
    val ctx = LocalContext.current
    val s = model.settings
    val progress by Indexer.progress.collectAsState()
    var paused by remember { mutableStateOf(s.paused) }
    var charging by remember { mutableStateOf(s.onlyCharging) }
    var checkHidden by remember { mutableStateOf(s.checkHidden) }
    val changes by Indexer.changes.collectAsState()
    val hidden by produceState(0 to 0, changes, progress.phase) {
        value = withContext(Dispatchers.IO) { model.db.hiddenCounts(Stego.VERSION) }
    }
    var columns by remember { mutableStateOf(s.columns) }
    var confirmReset by remember { mutableStateOf(false) }
    var licences by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    var preparing by remember { mutableStateOf(false) }
    var updateNote by remember { mutableStateOf("Choose a .tagsupdate file for this edition from Downloads.") }
    val pickUpdate = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null && !preparing) scope.launch {
            preparing = true
            updateNote = withContext(Dispatchers.IO) {
                try {
                    val file = CompactUpdate.prepare(ctx, uri)
                    "Open $file in Downloads to finish installing."
                } catch (_: Exception) {
                    "Could not prepare this update. Check free space or download the newer APK directly."
                }
            }
            preparing = false
        }
    }
    val st = model.stats
    Column(Modifier.fillMaxSize()) {
        TopBar("Settings", onBack = onBack)
        Column(Modifier.verticalScroll(rememberScrollState()).navigationBarsPadding().padding(bottom = 24.dp)) {
            SectionTitle("Library")
            Group {
                Line("Photos and videos", "%,d".format(st.total))
                Line("Tagged", "%,d of %,d".format(st.analysed, st.total))
                Line("Text read", "%,d of %,d pictures".format(st.read, st.toRead.coerceAtLeast(st.read)))
                Line("People", "%,d".format(st.people))
                Line(
                    "Now",
                    when (progress.phase) {
                        Progress.Phase.Scanning -> "Looking for photos"
                        Progress.Phase.Tagging -> "Tagging · %,d to go".format(progress.toTag)
                        Progress.Phase.Reading -> "Reading text · %,d to go".format(progress.toRead)
                        Progress.Phase.Checking -> "Checking for hidden content · %,d to go".format(progress.toCheck)
                        Progress.Phase.Paused -> "Paused"
                        Progress.Phase.Waiting -> progress.note.ifEmpty { "Waiting" }
                        Progress.Phase.Idle -> if (st.analysed >= st.total) "Up to date" else if (charging) "Waits for the charger" else "Waiting to start"
                    },
                )
            }
            SectionTitle("Indexing")
            Group {
                Toggle("Pause indexing", "Tags stops analysing until you turn this off.", paused) {
                    paused = it; s.paused = it
                    if (it) IndexWorker.stop(ctx) else IndexWorker.start(ctx, replace = true)
                }
                Toggle("Only while charging", "Analyse photos only when the phone is plugged in. New photos still appear at once.", charging) {
                    charging = it; s.onlyCharging = it
                    IndexWorker.schedule(ctx)
                    IndexWorker.start(ctx, replace = true)
                }
                Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text("Grid size", style = MaterialTheme.typography.bodyLarge)
                        Text("Photos in each row", style = MaterialTheme.typography.bodySmall, color = Palette.muted)
                    }
                    for (n in listOf(3, 4, 5)) {
                        Pill("$n", selected = columns == n, modifier = Modifier.padding(start = 6.dp)) { columns = n; s.columns = n; model.edited() }
                    }
                }
                Action("Look for new photos now") { IndexWorker.start(ctx, replace = true) }
                Action("Start over", "Forget every tag, name and the text read, and index again.") { confirmReset = true }
            }
            SectionTitle("Hidden content")
            Group {
                Toggle(
                    "Check every item",
                    "Once photos are tagged and read, Tags reads each file once for data hidden inside it: files tucked after a picture, encoded metadata, hiding in pixel and JPEG bits. Anything found can be saved from the photo's info.",
                    checkHidden,
                ) {
                    checkHidden = it; s.checkHidden = it
                    if (it) IndexWorker.start(ctx, replace = true)
                }
                Line("Checked", "%,d of %,d · %,d flagged".format(hidden.first, st.total, hidden.second))
                if (hidden.second > 0) Action("Show what was flagged", "The same as searching for hidden:yes.", onShowFlagged)
            }
            SectionTitle("Privacy")
            Group {
                Text(
                    "Tags works entirely on this phone. It has no internet permission, so your photos, tags, names and the text in your pictures cannot leave it. " +
                        "It never changes, moves or deletes your photos: an edit is saved as a new copy. The index stays in the app's private storage and isn't backed up.",
                    style = MaterialTheme.typography.bodyMedium, color = Palette.muted,
                    modifier = Modifier.padding(16.dp),
                )
            }
            SectionTitle("About")
            Group {
                Line("Version", BuildConfig.VERSION_NAME)
                Action("Prepare compact update", if (preparing) "Checking and rebuilding the APK…" else updateNote) {
                    if (!preparing) pickUpdate.launch(arrayOf("*/*"))
                }
                Action("Models and licences") { licences = true }
                Text(
                    "Tags for Android runs the same models as Tags for Mac, Windows and Linux: SigLIP 2 for tags, scenes" +
                        (if (model.meaningOn) " and search by meaning" else "") + ", YuNet and SFace for faces, PP-OCRv6 for text. tags.s41r4j.in",
                    style = MaterialTheme.typography.bodySmall, color = Palette.faint,
                    modifier = Modifier.padding(16.dp),
                )
            }
        }
    }
    if (confirmReset) {
        AlertDialog(
            onDismissRequest = { confirmReset = false },
            containerColor = Palette.raised,
            title = { Text("Start over?") },
            text = { Text("Tags forgets every tag, person, name and the text read, then indexes your photos again. Your photos aren't touched.") },
            confirmButton = {
                TextButton(onClick = {
                    confirmReset = false
                    scope.launch {
                        IndexWorker.stop(ctx)
                        withContext(Dispatchers.IO) { Indexer.reset(TagsApp.get(ctx)) }
                        model.edited()
                        IndexWorker.start(ctx, replace = true)
                    }
                }) { Text("Start over", color = Palette.accent) }
            },
            dismissButton = { TextButton(onClick = { confirmReset = false }) { Text("Cancel", color = Palette.muted) } },
        )
    }
    if (licences) {
        AlertDialog(
            onDismissRequest = { licences = false },
            containerColor = Palette.raised,
            title = { Text("Models and licences") },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState())) {
                    Text(LICENCES, style = MaterialTheme.typography.bodySmall, color = Palette.muted)
                }
            },
            confirmButton = { TextButton(onClick = { licences = false }) { Text("Close", color = Palette.accent) } },
        )
    }
}

private val LICENCES = """
SigLIP 2 base patch16-224 (Google): Apache 2.0. Image embeddings for tags, scenes and people details; in the full app also its text half and tokenizer, for search by meaning (ONNX export: onnx-community).
YuNet face detection (OpenCV Zoo): MIT.
SFace face recognition (OpenCV Zoo): Apache 2.0.
PP-OCRv6 small detection and recognition (PaddlePaddle): Apache 2.0.
Real-ESRGAN General x4v3 (Xintao Wang et al.): BSD 3-Clause. The editor's Enhance (ONNX export: Qualcomm AI Hub).
Silueta, a smaller U²-Net (U²-Net by Xuebin Qin et al.: Apache 2.0), as published by rembg (MIT). The editor's Remove background, in the full app.
ONNX Runtime (Microsoft): MIT.
Place names: GeoNames (geonames.org), CC BY 4.0.
Geist font (Vercel): SIL Open Font License 1.1.
AndroidX, Jetpack Compose, Kotlin coroutines: Apache 2.0.
AndroidX Media3 (ExoPlayer, Transformer), for the video editor: Apache 2.0.
jni and serde_json Rust crates, in the hidden-content check: MIT or Apache 2.0.
Coil (Coil Contributors): Apache 2.0.

The models' weights are stored at half size in the app (the search-by-meaning word table at a quarter) and the arithmetic is done at full precision, so they give the same results as on a computer.
""".trimIndent()

@Composable
private fun Group(content: @Composable () -> Unit) {
    Column(Modifier.padding(horizontal = 12.dp).fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(Palette.surface)) { content() }
}

@Composable
private fun Line(title: String, value: String) {
    Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(title, style = MaterialTheme.typography.bodyLarge, modifier = Modifier.weight(1f))
        Text(value, style = MaterialTheme.typography.bodyMedium, color = Palette.muted)
    }
}

@Composable
private fun Toggle(title: String, body: String, value: Boolean, onChange: (Boolean) -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable { onChange(!value) }.padding(horizontal = 16.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(title, style = MaterialTheme.typography.bodyLarge)
            Text(body, style = MaterialTheme.typography.bodySmall, color = Palette.muted)
        }
        Switch(
            checked = value, onCheckedChange = onChange,
            colors = SwitchDefaults.colors(checkedTrackColor = Palette.accent, checkedThumbColor = Palette.onAccent),
        )
    }
}

@Composable
private fun Action(title: String, body: String = "", onClick: () -> Unit) {
    Column(Modifier.fillMaxWidth().clickable(onClick = onClick).padding(horizontal = 16.dp, vertical = 13.dp)) {
        Text(title, style = MaterialTheme.typography.bodyLarge, color = Palette.accent)
        if (body.isNotEmpty()) {
            Spacer(Modifier.height(2.dp))
            Text(body, style = MaterialTheme.typography.bodySmall, color = Palette.muted)
        }
    }
}
