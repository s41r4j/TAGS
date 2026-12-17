package app.tags.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsBottomHeight
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.MergeType
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.tags.data.Face
import app.tags.data.Item
import app.tags.data.Person
import app.tags.index.Indexer

@Composable
fun PeopleScreen(model: Model, nav: Nav) {
    var showAll by remember { mutableStateOf(false) }
    val named = model.people.filter { it.name.isNotEmpty() }
    val frequent = model.people.filter { it.name.isEmpty() && it.count >= 2 }
    val once = model.people.filter { it.name.isEmpty() && it.count < 2 }
    Column(Modifier.fillMaxSize()) {
        TopBar("People", subtitle = if (model.people.isNotEmpty()) "Grouped by face, on this phone" else "")
        if (model.people.isEmpty()) {
            Empty("No people yet", "Faces are found and grouped as Tags looks at your photos. Name someone once to find them by name.")
            return@Column
        }
        LazyVerticalGrid(
            // Wider cells as the system text grows, so "Add name" and names still fit.
            columns = GridCells.Adaptive(96.dp * LocalDensity.current.fontScale.coerceIn(1f, 1.7f)),
            contentPadding = PaddingValues(start = 10.dp, end = 10.dp, bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            fun section(title: String) = item(span = { GridItemSpan(maxLineSpan) }, key = "t$title") { SectionTitle(title, inset = 0.dp) }
            if (named.isNotEmpty()) {
                section("Named")
                items(named, key = { it.id }) { PersonCell(it) { nav.go(Screen.PersonPage(it.id)) } }
            }
            if (frequent.isNotEmpty()) {
                section("Not named yet")
                items(frequent, key = { it.id }) { PersonCell(it) { nav.go(Screen.PersonPage(it.id)) } }
            }
            if (once.isNotEmpty()) {
                if (showAll) {
                    section("Seen once")
                    items(once, key = { it.id }) { PersonCell(it) { nav.go(Screen.PersonPage(it.id)) } }
                } else {
                    item(span = { GridItemSpan(maxLineSpan) }, key = "more") {
                        TextButton(onClick = { showAll = true }) { Text(if (once.size == 1) "Show 1 person seen once" else "Show %,d people seen once".format(once.size), color = Palette.accent) }
                    }
                }
            }
        }
    }
}

@Composable
private fun PersonCell(p: Person, onClick: () -> Unit) {
    Column(
        Modifier.clickable(onClick = onClick).padding(4.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        FaceAvatar(p.cover, p.box, 84.dp)
        Spacer(Modifier.height(6.dp))
        Text(
            p.name.ifEmpty { "Add name" },
            style = MaterialTheme.typography.labelLarge,
            color = if (p.name.isEmpty()) Palette.faint else Palette.text,
            maxLines = 1, overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center,
        )
        Text("%,d".format(p.count), style = MaterialTheme.typography.labelSmall, color = Palette.faint)
    }
}

@Composable
fun PersonScreen(model: Model, id: Long, nav: Nav) {
    val person = model.people.firstOrNull { it.id == id }
    var items by remember { mutableStateOf<List<Item>>(emptyList()) }
    var rename by remember { mutableStateOf(false) }
    var merge by remember { mutableStateOf(false) }
    var faces by remember { mutableStateOf<List<Face>>(emptyList()) }
    var notThem by remember { mutableStateOf<Face?>(null) }
    val changes by Indexer.changes.collectAsState()
    LaunchedEffect(id, changes) { items = model.ofPerson(id); faces = model.facesOf(id) }
    if (person == null) {
        // Merged into someone else.
        LaunchedEffect(Unit) { nav.back() }
        return
    }
    Column(Modifier.fillMaxSize()) {
        TopBar(person.name.ifEmpty { "Someone" }, subtitle = count(person.count, "photo"), onBack = { nav.back() }) {
            IconButton(onClick = { merge = true }) { Icon(Icons.Rounded.MergeType, "Same person as…", tint = Palette.muted) }
            IconButton(onClick = { rename = true }) { Icon(Icons.Rounded.Edit, "Name", tint = Palette.muted) }
        }
        MediaGrid(
            sections = listOf(Section("", items)),
            columns = model.settings.columns,
            onOpen = { all, i -> nav.go(Screen.Viewer(all, i)) },
            header = { Column {
                Row(Modifier.fillMaxWidth().padding(16.dp), verticalAlignment = Alignment.CenterVertically) {
                    FaceAvatar(person.cover, person.box, 64.dp)
                    Spacer(Modifier.width(14.dp))
                    if (person.name.isEmpty()) {
                        TextButton(onClick = { rename = true }) { Text("Add a name to find them by name", color = Palette.accent) }
                    } else {
                        Text("Search \"${person.name}\" anywhere to find these photos.", style = MaterialTheme.typography.bodyMedium, color = Palette.muted)
                    }
                }
                if (faces.size > 1) {
                    // Every face grouped here: tap one that is someone else to take it out.
                    Column {
                        Text(
                            "${count(faces.size, "face")} · tap one that isn't ${person.name.ifEmpty { "them" }}",
                            style = MaterialTheme.typography.labelMedium, color = Palette.faint,
                            modifier = Modifier.padding(start = 16.dp, bottom = 8.dp),
                        )
                        LazyRow(
                            contentPadding = PaddingValues(horizontal = 16.dp),
                            horizontalArrangement = Arrangement.spacedBy(10.dp),
                            modifier = Modifier.padding(bottom = 14.dp),
                        ) {
                            items(faces, key = { it.id }) { f ->
                                FaceAvatar(f.item, f.box, 52.dp, Modifier.clickable { notThem = f })
                            }
                        }
                    }
                }
            } },
            contentPadding = PaddingValues(bottom = 12.dp),
        )
        Spacer(Modifier.windowInsetsBottomHeight(WindowInsets.navigationBars))
    }
    notThem?.let { f ->
        AlertDialog(
            onDismissRequest = { notThem = null },
            icon = { FaceAvatar(f.item, f.box, 72.dp) },
            title = { Text("Not ${person.name.ifEmpty { "this person" }}?") },
            text = { Text("This face becomes someone of its own, and Tags won't group the two again.", color = Palette.muted) },
            confirmButton = { TextButton(onClick = { model.splitFace(f.id); notThem = null }) { Text("Not them", color = Palette.accent) } },
            dismissButton = { TextButton(onClick = { notThem = null }) { Text("Cancel", color = Palette.muted) } },
            containerColor = Palette.raised,
        )
    }
    if (rename) NameDialog(person.name, onDismiss = { rename = false }) { model.renamePerson(id, it); rename = false }
    if (merge) MergeDialog(model.people.filter { it.id != id }, onDismiss = { merge = false }) { other ->
        merge = false
        // Keep the named one (or the one with more photos) and fold the other into it.
        val keep = if (other.name.isNotEmpty() && person.name.isEmpty()) other else if (person.name.isEmpty() && other.count > person.count) other else person
        val drop = if (keep.id == person.id) other else person
        model.mergePeople(keep.id, drop.id)
        if (keep.id != person.id) { nav.back(); nav.go(Screen.PersonPage(keep.id)) }
    }
}

@Composable
fun NameDialog(current: String, onDismiss: () -> Unit, onSave: (String) -> Unit) {
    var text by remember { mutableStateOf(current) }
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = Palette.raised,
        title = { Text("Who is this?") },
        text = {
            OutlinedTextField(
                value = text, onValueChange = { text = it }, singleLine = true, placeholder = { Text("Name") },
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done, capitalization = KeyboardCapitalization.Words),
                keyboardActions = KeyboardActions(onDone = { onSave(text) }),
                colors = OutlinedTextFieldDefaults.colors(focusedBorderColor = Palette.accent, cursorColor = Palette.accent),
            )
        },
        confirmButton = { TextButton(onClick = { onSave(text) }) { Text("Save", color = Palette.accent) } },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel", color = Palette.muted) } },
    )
}

@Composable
private fun MergeDialog(people: List<Person>, onDismiss: () -> Unit, onPick: (Person) -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = Palette.raised,
        title = { Text("Same person as…") },
        text = {
            LazyColumn(Modifier.heightIn(max = 420.dp)) {
                items(people.take(300), key = { it.id }) { p ->
                    Row(
                        Modifier.fillMaxWidth().clickable { onPick(p) }.padding(vertical = 6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        FaceAvatar(p.cover, p.box, 40.dp)
                        Spacer(Modifier.width(12.dp))
                        Column {
                            Text(p.name.ifEmpty { "Not named" }, style = MaterialTheme.typography.bodyLarge, color = if (p.name.isEmpty()) Palette.muted else Palette.text)
                            Text(count(p.count, "photo"), style = MaterialTheme.typography.bodySmall, color = Palette.faint)
                        }
                    }
                }
            }
        },
        confirmButton = {},
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel", color = Palette.muted) } },
    )
}
