package app.tags.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.History
import androidx.compose.material.icons.rounded.LocalOffer
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.tags.data.Item

/** Search: type anything that's in a picture, the words in it, a person, a place or a date. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun SearchScreen(model: Model, nav: Nav) {
    val focus = remember { FocusRequester() }
    val fm = LocalFocusManager.current
    LaunchedEffect(Unit) { if (model.query.isEmpty()) runCatching { focus.requestFocus() } }
    Column(Modifier.fillMaxSize()) {
        Row(
            Modifier
                .statusBarsPadding()
                .padding(horizontal = 12.dp, vertical = 10.dp)
                .fillMaxWidth()
                .clip(RoundedCornerShape(14.dp))
                .background(Palette.raised)
                .border(1.dp, Palette.line, RoundedCornerShape(14.dp))
                .padding(start = 12.dp, end = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(Icons.Rounded.Search, null, tint = Palette.muted, modifier = Modifier.size(22.dp))
            Box(Modifier.weight(1f).padding(horizontal = 10.dp, vertical = 14.dp)) {
                if (model.query.isEmpty()) {
                    Text("Search photos, text, people, places", color = Palette.faint, style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                BasicTextField(
                    value = model.query,
                    onValueChange = { model.type(it) },
                    singleLine = true,
                    textStyle = MaterialTheme.typography.bodyLarge.copy(color = Palette.text),
                    cursorBrush = SolidColor(Palette.accent),
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                    keyboardActions = KeyboardActions(onSearch = { model.search(model.query); fm.clearFocus() }),
                    modifier = Modifier.fillMaxWidth().focusRequester(focus),
                )
            }
            if (model.query.isNotEmpty()) {
                IconButton(onClick = { model.clearSearch() }) { Icon(Icons.Rounded.Close, "Clear", tint = Palette.muted) }
            }
        }
        val results = model.results
        if (model.query.isBlank()) {
            ExploreList(model, nav)
        } else {
            val head: @Composable () -> Unit = {
                Column {
                    if (model.suggestPeople.isNotEmpty() || model.suggestTags.isNotEmpty()) {
                        LazyRow(
                            contentPadding = PaddingValues(horizontal = 12.dp),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            modifier = Modifier.padding(bottom = 6.dp),
                        ) {
                            items(model.suggestPeople, key = { "p" + it.id }) { p ->
                                Row(
                                    Modifier.clip(RoundedCornerShape(50)).background(Palette.raised)
                                        .clickable { fm.clearFocus(); nav.go(Screen.PersonPage(p.id)) }
                                        .padding(start = 4.dp, end = 12.dp, top = 4.dp, bottom = 4.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    FaceAvatar(p.cover, p.box, 26.dp)
                                    Spacer(Modifier.width(7.dp))
                                    Text(p.name, style = MaterialTheme.typography.labelLarge)
                                }
                            }
                            items(model.suggestTags, key = { "t" + it.name }) { t ->
                                Pill("${t.name}  ${t.count}") { fm.clearFocus(); nav.go(Screen.Collection(t.name, Source.TagName(t.name))) }
                            }
                        }
                    }
                    if (results != null || model.searching) {
                        Row(
                            Modifier.fillMaxWidth().padding(start = 16.dp, end = 12.dp, top = 2.dp, bottom = 6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            val n = results?.size ?: 0
                            Text(
                                when {
                                    model.searching -> "Looking by meaning…"
                                    n == 0 -> "No matches"
                                    model.byMeaning && model.nearOnly -> "Nothing close: the nearest %,d".format(n)
                                    model.byMeaning -> "%,d by meaning, best first".format(n)
                                    model.someWords -> "None has every word. %,d with some of them".format(n)
                                    else -> count(n, "match", "matches")
                                },
                                style = MaterialTheme.typography.labelMedium, color = Palette.muted,
                                modifier = Modifier.weight(1f),
                            )
                            if (model.meaningOn) {
                                Segmented(
                                    listOf("Every word", "By meaning"),
                                    selected = if (model.byMeaning || (model.searching && model.meaningChoice != false)) 1 else 0,
                                ) { model.chooseMeaning(it == 1) }
                            }
                        }
                    }
                }
            }
            if (results != null && results.isEmpty() && !model.searching) {
                Column {
                    head()
                    Empty(
                        "Nothing found",
                        if (model.meaningOn) "Try other words, or describe the picture: \"kids playing in the snow\", \"receipt from a restaurant\"."
                        else "Try another word: a thing (\"dog\", \"receipt\"), words in a picture, a place, a name or a year.",
                    )
                }
            } else {
                MediaGrid(
                    sections = listOf(Section("", results ?: emptyList())),
                    columns = model.settings.columns,
                    onOpen = { items, i -> model.search(model.query); fm.clearFocus(); nav.go(Screen.Viewer(items, i)) },
                    header = head,
                    contentPadding = PaddingValues(bottom = 12.dp),
                )
            }
        }
    }
}

/** Two or three choices side by side, one selected. */
@Composable
private fun Segmented(options: List<String>, selected: Int, onSelect: (Int) -> Unit) {
    Row(
        Modifier.clip(RoundedCornerShape(50)).background(Palette.raised).border(1.dp, Palette.line, RoundedCornerShape(50)).padding(2.dp),
    ) {
        options.forEachIndexed { i, label ->
            val on = i == selected
            Text(
                label,
                style = MaterialTheme.typography.labelMedium,
                color = if (on) Palette.onAccent else Palette.muted,
                modifier = Modifier.clip(RoundedCornerShape(50))
                    .background(if (on) Palette.accent else Color.Transparent)
                    .clickable(enabled = !on) { onSelect(i) }
                    .padding(horizontal = 10.dp, vertical = 5.dp),
            )
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun ExploreList(model: Model, nav: Nav) {
    val e = model.explore
    val fm = LocalFocusManager.current
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 24.dp)) {
        if (e.recent.isNotEmpty()) {
            item { SectionTitle("Recent") }
            items(e.recent, key = { "r$it" }) { q ->
                Row(
                    Modifier.fillMaxWidth().clickable { model.type(q); model.search(q) }.padding(start = 16.dp, end = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(Icons.Rounded.History, null, tint = Palette.faint, modifier = Modifier.size(18.dp))
                    Text(q, style = MaterialTheme.typography.bodyLarge, modifier = Modifier.weight(1f).padding(horizontal = 12.dp))
                    IconButton(onClick = { model.forgetSearch(q) }) { Icon(Icons.Rounded.Close, "Remove", tint = Palette.faint, modifier = Modifier.size(18.dp)) }
                }
            }
        }
        if (e.shortcuts.isNotEmpty()) {
            item { SectionTitle("Explore") }
            item {
                LazyRow(contentPadding = PaddingValues(horizontal = 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    items(e.shortcuts, key = { it.title }) { s ->
                        Card(s.title, s.count, s.cover) {
                            fm.clearFocus()
                            nav.go(Screen.Collection(s.title, if (s.query == "video") Source.Videos else Source.TagName(s.query)))
                        }
                    }
                }
            }
        }
        if (e.places.isNotEmpty()) {
            item { SectionTitle("Places") }
            item {
                LazyRow(contentPadding = PaddingValues(horizontal = 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    items(e.places, key = { it.name }) { t -> Card(t.name, t.count, t.cover) { nav.go(Screen.Collection(t.name, Source.TagName(t.name))) } }
                }
            }
        }
        if (e.things.isNotEmpty()) {
            item { SectionTitle("Things in your photos") }
            item {
                FlowRow(
                    Modifier.padding(horizontal = 12.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    for (t in e.things) Pill(t.name) { nav.go(Screen.Collection(t.name, Source.TagName(t.name))) }
                }
            }
        }
        if (e.shortcuts.isEmpty() && e.things.isEmpty()) {
            item {
                Empty(
                    "Search starts working as Tags looks at your photos",
                    "Try \"beach\", \"receipt\", the words on a sign or a screenshot, a person's name or \"2023\".",
                )
            }
        }
        item {
            Row(Modifier.padding(horizontal = 16.dp, vertical = 20.dp), verticalAlignment = Alignment.CenterVertically) {
                Icon(Icons.Rounded.LocalOffer, null, tint = Palette.faint, modifier = Modifier.size(16.dp))
                Text(
                    "Everything is worked out on this phone. Tags has no internet access.",
                    style = MaterialTheme.typography.bodySmall, color = Palette.faint, modifier = Modifier.padding(start = 8.dp),
                )
            }
        }
    }
}

@Composable
private fun Card(title: String, count: Int, cover: Item?, onClick: () -> Unit) {
    Box(
        // Wider as the system text grows, so a title like "Screenshots" isn't broken mid-word.
        Modifier.width(132.dp * LocalDensity.current.fontScale.coerceIn(1f, 1.6f)).aspectRatio(0.82f).clip(RoundedCornerShape(14.dp)).background(Palette.raised).clickable(onClick = onClick),
    ) {
        if (cover != null) ThumbImage(cover, Modifier.fillMaxSize(), side = 400)
        Box(Modifier.fillMaxSize().background(Brush.verticalGradient(0.45f to Color.Transparent, 1f to Color(0xCC000000))))
        Column(Modifier.align(Alignment.BottomStart).padding(10.dp)) {
            Text(title.replaceFirstChar { it.uppercase() }, style = MaterialTheme.typography.titleSmall, color = Color.White, maxLines = 2, overflow = TextOverflow.Ellipsis)
            Text("%,d".format(count), style = MaterialTheme.typography.labelSmall, color = Color(0xCCFFFFFF))
        }
    }
}
