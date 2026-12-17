package app.tags.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.windowInsetsBottomHeight
import androidx.compose.foundation.layout.Spacer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.People
import androidx.compose.material.icons.rounded.PhotoLibrary
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationBarItemDefaults
import androidx.compose.material3.NavigationRail
import androidx.compose.material3.NavigationRailItem
import androidx.compose.material3.NavigationRailItemDefaults
import androidx.compose.material3.VerticalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.viewmodel.compose.viewModel
import app.tags.data.Item
import app.tags.index.Indexer

/** Where the app is. Home holds the three tabs; the rest stack on top. */
sealed interface Screen {
    data object Home : Screen
    class Viewer(val items: List<Item>, val index: Int) : Screen
    class Collection(val title: String, val source: Source, val subtitle: String = "") : Screen
    class PersonPage(val id: Long) : Screen
    data object Settings : Screen
    class Edit(val item: Item) : Screen
    class VideoEdit(val items: List<Item>) : Screen
}

sealed interface Source {
    data class TagName(val name: String) : Source
    data object Videos : Source
}

enum class Tab(val label: String, val icon: ImageVector) {
    Library("Library", Icons.Rounded.PhotoLibrary),
    Search("Search", Icons.Rounded.Search),
    People("People", Icons.Rounded.People),
}

class Nav {
    val stack = mutableStateListOf<Screen>(Screen.Home)
    val top get() = stack.last()
    fun go(s: Screen) { stack += s }
    fun back(): Boolean = if (stack.size > 1) { stack.removeAt(stack.size - 1); true } else false
}

@Composable
fun App(model: Model = viewModel()) {
    val nav = remember { Nav() }
    var tab by rememberSaveable { mutableStateOf(Tab.Library) }
    BackHandler(enabled = nav.stack.size > 1 || tab != Tab.Library) {
        if (!nav.back()) tab = Tab.Library
    }
    Box(Modifier.fillMaxSize().background(Palette.bg)) {
        AnimatedContent(
            targetState = nav.top,
            transitionSpec = { fadeIn() togetherWith fadeOut() },
            label = "screen",
        ) { screen ->
            when (screen) {
                Screen.Home -> Home(model, nav, tab) { tab = it }
                is Screen.Viewer -> Viewer(model, screen.items, screen.index, onBack = { nav.back() }, onTag = { nav.go(Screen.Collection(it, Source.TagName(it))) }, onPerson = { nav.go(Screen.PersonPage(it)) }, onEdit = { nav.go(if (it.video) Screen.VideoEdit(listOf(it)) else Screen.Edit(it)) }, onMakeVideo = { nav.go(Screen.VideoEdit(listOf(it))) })
                is Screen.Edit -> Editor(screen.item, onClose = { nav.back() })
                is Screen.VideoEdit -> VideoEditor(screen.items, onClose = { nav.back() })
                is Screen.Collection -> CollectionScreen(model, screen, nav)
                is Screen.PersonPage -> PersonScreen(model, screen.id, nav)
                Screen.Settings -> SettingsScreen(model, onBack = { nav.back() }, onShowFlagged = {
                    model.type("hidden:yes"); model.search("hidden:yes", remember = false); tab = Tab.Search; nav.back()
                })
            }
        }
    }
}

@Composable
private fun Home(model: Model, nav: Nav, tab: Tab, onTab: (Tab) -> Unit) {
    val content: @Composable () -> Unit = {
        when (tab) {
            Tab.Library -> LibraryScreen(model, nav)
            Tab.Search -> SearchScreen(model, nav)
            Tab.People -> PeopleScreen(model, nav)
        }
    }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        // Sideways (landscape, a tablet, an open foldable): tabs down the side, so the photos get the height.
        if (maxWidth > maxHeight && maxWidth >= 600.dp) {
            Row(Modifier.fillMaxSize()) {
                NavigationRail(
                    containerColor = Palette.surface,
                    windowInsets = WindowInsets.systemBars.only(WindowInsetsSides.Vertical + WindowInsetsSides.Start),
                ) {
                    Spacer(Modifier.weight(1f))
                    for (t in Tab.entries) {
                        NavigationRailItem(
                            selected = t == tab,
                            onClick = { onTab(t) },
                            icon = { Icon(t.icon, null) },
                            label = { Text(t.label) },
                            colors = NavigationRailItemDefaults.colors(
                                selectedIconColor = Palette.onAccent,
                                selectedTextColor = Palette.text,
                                indicatorColor = Palette.accent,
                                unselectedIconColor = Palette.muted,
                                unselectedTextColor = Palette.muted,
                            ),
                        )
                    }
                    Spacer(Modifier.weight(1f))
                }
                VerticalDivider(color = Palette.line)
                Box(Modifier.weight(1f).consumeWindowInsets(WindowInsets.systemBars.only(WindowInsetsSides.Start))) { content() }
            }
            return@BoxWithConstraints
        }
        Column(Modifier.fillMaxSize()) {
            Box(Modifier.weight(1f)) { content() }
            HorizontalDivider(color = Palette.line)
            NavigationBar(containerColor = Palette.surface, tonalElevation = 0.dp, windowInsets = WindowInsets.navigationBars) {
                for (t in Tab.entries) {
                    NavigationBarItem(
                        selected = t == tab,
                        onClick = { onTab(t) },
                        icon = { Icon(t.icon, null) },
                        label = { Text(t.label) },
                        colors = NavigationBarItemDefaults.colors(
                            selectedIconColor = Palette.onAccent,
                            selectedTextColor = Palette.text,
                            indicatorColor = Palette.accent,
                            unselectedIconColor = Palette.muted,
                            unselectedTextColor = Palette.muted,
                        ),
                    )
                }
            }
        }
    }
}

@Composable
fun TopBar(title: String, subtitle: String = "", onBack: (() -> Unit)? = null, actions: @Composable () -> Unit = {}) {
    Row(
        Modifier.fillMaxWidth().statusBarsPadding().padding(start = if (onBack == null) 16.dp else 4.dp, end = 6.dp, top = 6.dp, bottom = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (onBack != null) IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Rounded.ArrowBack, "Back") }
        Column(Modifier.weight(1f)) {
            Text(title, style = if (onBack == null) MaterialTheme.typography.headlineMedium else MaterialTheme.typography.titleLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (subtitle.isNotEmpty()) Text(subtitle, style = MaterialTheme.typography.bodySmall, color = Palette.muted)
        }
        actions()
    }
}

@Composable
private fun LibraryScreen(model: Model, nav: Nav) {
    val progress by Indexer.progress.collectAsState()
    Column(Modifier.fillMaxSize()) {
        TopBar(
            "Library",
            subtitle = if (model.stats.total > 0) if (model.stats.total == 1) "1 photo or video" else "%,d photos and videos".format(model.stats.total) else "",
        ) {
            IconButton(onClick = { nav.go(Screen.Settings) }) { Icon(Icons.Rounded.Settings, "Settings", tint = Palette.muted) }
        }
        if (model.loaded && model.library.isEmpty() && !progress.busy) {
            Empty("No photos yet", "Photos and videos on this phone appear here, and Tags starts tagging them straight away.")
        }
        MediaGrid(
            sections = model.sections,
            columns = model.settings.columns,
            onOpen = { items, i -> nav.go(Screen.Viewer(items, i)) },
            header = {
                StatusCard(progress, model.stats.total, model.stats.analysed, model.settings.paused) { nav.go(Screen.Settings) }
            },
            contentPadding = PaddingValues(bottom = 12.dp),
        )
    }
}

@Composable
private fun CollectionScreen(model: Model, screen: Screen.Collection, nav: Nav) {
    var items by remember { mutableStateOf<List<Item>?>(null) }
    val changes by Indexer.changes.collectAsState()
    LaunchedEffect(screen, changes) {
        items = when (val s = screen.source) {
            is Source.TagName -> model.withTag(s.name)
            Source.Videos -> model.videos()
        }
    }
    Column(Modifier.fillMaxSize()) {
        val n = items?.size
        TopBar(screen.title.replaceFirstChar { it.uppercase() }, subtitle = if (n != null) count(n, "item") else "", onBack = { nav.back() })
        val list = items ?: return@Column
        if (list.isEmpty()) Empty("Nothing here", "No photos have this tag any more.")
        MediaGrid(
            sections = listOf(Section("", list)),
            columns = model.settings.columns,
            onOpen = { all, i -> nav.go(Screen.Viewer(all, i)) },
            contentPadding = PaddingValues(bottom = 24.dp),
        )
        Spacer(Modifier.windowInsetsBottomHeight(WindowInsets.navigationBars))
    }
}
