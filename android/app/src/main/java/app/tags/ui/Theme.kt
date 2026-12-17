package app.tags.ui

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp
import app.tags.R

/** The desktop's Graphite theme (ui/style.css) and its gold accent. */
object Palette {
    val bg = Color(0xFF0E0E0F)
    val surface = Color(0xFF161617)
    val raised = Color(0xFF1E1E20)
    val raised2 = Color(0xFF2A2A2D)
    val line = Color(0x12FFFFFF)
    val lineStrong = Color(0x21FFFFFF)
    val text = Color(0xFFEDEDEA)
    val muted = Color(0xFFA2A29D)
    val faint = Color(0xFF6E6E6A)
    val accent = Color(0xFFE8D2A0)
    val accentDeep = Color(0xFFC29A5B)
    val onAccent = Color(0xFF2B2113)
    val stage = Color(0xFF0A0A0A)
}

@OptIn(androidx.compose.ui.text.ExperimentalTextApi::class)
private fun geist(weight: Int) = Font(
    R.font.geist, FontWeight(weight),
    variationSettings = FontVariation.Settings(FontVariation.weight(weight)),
)

@OptIn(androidx.compose.ui.text.ExperimentalTextApi::class)
val Geist = FontFamily(geist(400), geist(500), geist(600), geist(700))

private fun style(size: Int, weight: Int, line: Int, tracking: Float = 0f) = TextStyle(
    fontFamily = Geist, fontWeight = FontWeight(weight), fontSize = size.sp, lineHeight = line.sp,
    letterSpacing = tracking.sp,
)

private val type = Typography(
    displaySmall = style(32, 600, 38, -0.6f),
    headlineMedium = style(26, 600, 32, -0.4f),
    headlineSmall = style(22, 600, 28, -0.3f),
    titleLarge = style(19, 600, 25, -0.2f),
    titleMedium = style(16, 600, 22, -0.1f),
    titleSmall = style(14, 600, 20),
    bodyLarge = style(16, 400, 23),
    bodyMedium = style(14, 400, 20),
    bodySmall = style(12, 400, 17),
    labelLarge = style(14, 500, 20),
    labelMedium = style(12, 500, 16),
    labelSmall = style(11, 500, 14, 0.2f),
)

private val colors = darkColorScheme(
    primary = Palette.accent,
    onPrimary = Palette.onAccent,
    primaryContainer = Palette.raised2,
    onPrimaryContainer = Palette.text,
    secondary = Palette.accentDeep,
    onSecondary = Palette.onAccent,
    secondaryContainer = Palette.raised2,
    onSecondaryContainer = Palette.text,
    background = Palette.bg,
    onBackground = Palette.text,
    surface = Palette.bg,
    onSurface = Palette.text,
    surfaceVariant = Palette.raised,
    onSurfaceVariant = Palette.muted,
    surfaceContainerLowest = Palette.bg,
    surfaceContainerLow = Palette.surface,
    surfaceContainer = Palette.surface,
    surfaceContainerHigh = Palette.raised,
    surfaceContainerHighest = Palette.raised2,
    outline = Palette.lineStrong,
    outlineVariant = Palette.line,
    inverseSurface = Palette.text,
    inverseOnSurface = Palette.bg,
    error = Color(0xFFE5837F),
)

@Composable
fun TagsTheme(content: @Composable () -> Unit) {
    MaterialTheme(colorScheme = colors, typography = type) {
        // Text and icons outside a Surface take this colour (it would be black otherwise).
        androidx.compose.runtime.CompositionLocalProvider(
            androidx.compose.material3.LocalContentColor provides Palette.text,
            content = content,
        )
    }
}
