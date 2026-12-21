package app.tags

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.Settings as AndroidSettings
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.SystemBarStyle
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.Column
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
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Face
import androidx.compose.material.icons.rounded.Lock
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.TextFields
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import app.tags.index.IndexWorker
import app.tags.index.Indexer
import app.tags.data.Scanner
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import app.tags.ui.App
import app.tags.ui.Palette
import app.tags.ui.TagsTheme

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge(SystemBarStyle.dark(android.graphics.Color.TRANSPARENT), SystemBarStyle.dark(android.graphics.Color.TRANSPARENT))
        super.onCreate(savedInstanceState)
        setContent { TagsTheme { Root() } }
    }
}

enum class Access { None, Partial, Full }

fun access(ctx: android.content.Context): Access {
    fun has(p: String) = ctx.checkSelfPermission(p) == PackageManager.PERMISSION_GRANTED
    return when {
        Build.VERSION.SDK_INT >= 33 && has(Manifest.permission.READ_MEDIA_IMAGES) && has(Manifest.permission.READ_MEDIA_VIDEO) -> Access.Full
        Build.VERSION.SDK_INT >= 33 && (has(Manifest.permission.READ_MEDIA_IMAGES) || has(Manifest.permission.READ_MEDIA_VIDEO)) -> Access.Partial
        Build.VERSION.SDK_INT < 33 && has(Manifest.permission.READ_EXTERNAL_STORAGE) -> Access.Full
        Build.VERSION.SDK_INT >= 34 && has(Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED) -> Access.Partial
        else -> Access.None
    }
}

fun wanted(): Array<String> = buildList {
    if (Build.VERSION.SDK_INT >= 33) {
        add(Manifest.permission.READ_MEDIA_IMAGES)
        add(Manifest.permission.READ_MEDIA_VIDEO)
    } else {
        add(Manifest.permission.READ_EXTERNAL_STORAGE)
    }
    if (Build.VERSION.SDK_INT >= 34) add(Manifest.permission.READ_MEDIA_VISUAL_USER_SELECTED)
    add(Manifest.permission.ACCESS_MEDIA_LOCATION)
}.toTypedArray()

@Composable
private fun Root() {
    val ctx = androidx.compose.ui.platform.LocalContext.current
    var grantRevision by remember { mutableStateOf(0) }
    var limitedReady by remember { mutableStateOf(false) }
    var granted by remember { mutableStateOf(access(ctx)) }
    val settings = TagsApp.get(ctx).settings
    var asked by remember { mutableStateOf(settings.askedAccess) }
    // Android stops showing its dialog after the second "Don't allow": then only Settings can grant
    // access. Remembered across launches, so the right button shows straight away.
    var blocked by remember { mutableStateOf(settings.askedAccess && access(ctx) == Access.None && !needsRationaleOrFirst(ctx)) }
    // Asked after photos, never before: the progress notification while indexing.
    val notify = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {}
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
        limitedReady = false
        grantRevision++
        granted = access(ctx)
        asked = true
        settings.askedAccess = true
        blocked = granted == Access.None && !needsRationaleOrFirst(ctx)
        if (granted != Access.None) {
            TagsApp.get(ctx).settings.onboarded = true
            IndexWorker.schedule(ctx)
            IndexWorker.start(ctx, replace = true)
            if (Build.VERSION.SDK_INT >= 33 && ctx.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
                notify.launch(Manifest.permission.POST_NOTIFICATIONS)
            }
        }
    }
    // Access can change in system settings while Tags is in the background.
    val owner = LocalLifecycleOwner.current
    LaunchedEffect(owner, grantRevision) {
        owner.lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            val now = access(ctx)
            if (now != granted) {
                limitedReady = false
                granted = now
            }
            // Update visibility even when AI is paused or waiting for the charger.
            if (now == Access.Partial) {
                val app = TagsApp.get(ctx)
                withContext(Dispatchers.IO) { Scanner(app, app.db).scan() }
                Indexer.changes.value++
                limitedReady = true
            }
            blocked = now == Access.None && settings.askedAccess && !needsRationaleOrFirst(ctx)
            if (now != Access.None) {
                IndexWorker.schedule(ctx)
                IndexWorker.start(ctx)
            }
        }
    }
    if (granted == Access.Partial && !limitedReady) {
        androidx.compose.material3.CircularProgressIndicator()
        return
    }
    when (granted) {
        Access.None -> Welcome(asked, blocked) {
            if (blocked) openAppSettings(ctx) else launcher.launch(wanted())
        }
        Access.Partial -> Column(Modifier.fillMaxSize()) {
            Row(
                Modifier.fillMaxWidth().background(Palette.raised).statusBarsPadding().clickable { launcher.launch(wanted()) }.padding(horizontal = 16.dp, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text("Tags has limited access to your photos and videos. Tap to allow all, so search covers everything.", style = MaterialTheme.typography.bodySmall, color = Palette.text)
            }
            // The banner already sits below the status bar: don't pad the app for it again.
            Box(Modifier.weight(1f).consumeWindowInsets(WindowInsets.statusBars)) { App() }
        }
        Access.Full -> App()
    }
}

private fun needsRationaleOrFirst(ctx: android.content.Context): Boolean {
    val a = ctx as? ComponentActivity ?: return true
    return wanted().any { a.shouldShowRequestPermissionRationale(it) }
}

private fun openAppSettings(ctx: android.content.Context) {
    ctx.startActivity(
        Intent(AndroidSettings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", ctx.packageName, null))
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
    )
}

@Composable
private fun Welcome(denied: Boolean, blocked: Boolean, onAllow: () -> Unit) {
    // Scrolls when it doesn't fit (landscape, large text); centred when it does.
    BoxWithConstraints(Modifier.fillMaxSize().background(Palette.bg).statusBarsPadding().navigationBarsPadding()) {
        Column(
            Modifier.verticalScroll(rememberScrollState()).heightIn(min = maxHeight).widthIn(max = 560.dp).padding(horizontal = 28.dp, vertical = 16.dp),
            verticalArrangement = Arrangement.Center,
        ) {
            Image(painterResource(R.drawable.ic_launcher_foreground), null, modifier = Modifier.size(112.dp).clip(RoundedCornerShape(28.dp)).background(Palette.raised))
            Spacer(Modifier.height(20.dp))
            Text("Find any photo\nby what's in it.", style = MaterialTheme.typography.displaySmall)
            Spacer(Modifier.height(12.dp))
            Text(
                "Tags looks at every photo and video on your phone and makes it searchable: the things in it, the words in it, the people in it, where and when.",
                style = MaterialTheme.typography.bodyLarge, color = Palette.muted,
            )
            Spacer(Modifier.height(24.dp))
            Point(Icons.Rounded.Search, "Search \"dog\", \"receipt\", \"sunset\" or \"birthday cake\"")
            Point(Icons.Rounded.TextFields, "Finds the words in screenshots, signs and documents")
            Point(Icons.Rounded.Face, "Groups faces so you can find people by name")
            Point(Icons.Rounded.Lock, "All on this phone. Tags has no internet access")
            Spacer(Modifier.height(32.dp))
            Button(
                onClick = onAllow,
                modifier = Modifier.fillMaxWidth().height(52.dp),
                shape = RoundedCornerShape(14.dp),
                colors = ButtonDefaults.buttonColors(containerColor = Palette.accent, contentColor = Palette.onAccent),
            ) { Text(if (blocked) "Allow access in Settings" else "Allow access to photos", style = MaterialTheme.typography.titleSmall) }
            if (denied) {
                Spacer(Modifier.height(10.dp))
                Text(
                    if (blocked) "In Settings, open Permissions, then Photos and videos, and choose Allow all. Tags never changes or uploads your photos."
                    else "Tags needs to read your photos and videos to index them. It never changes or uploads them.",
                    style = MaterialTheme.typography.bodySmall, color = Palette.faint,
                )
            }
        }
    }
}

@Composable
private fun Point(icon: ImageVector, text: String) {
    Row(Modifier.padding(vertical = 7.dp), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.size(32.dp).clip(CircleShape).background(Palette.raised), contentAlignment = Alignment.Center) {
            Icon(icon, null, tint = Palette.accent, modifier = Modifier.size(17.dp))
        }
        Spacer(Modifier.width(12.dp))
        Text(text, style = MaterialTheme.typography.bodyMedium)
    }
}
