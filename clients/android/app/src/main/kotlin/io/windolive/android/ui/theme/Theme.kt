package io.windolive.android.ui.theme

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

val ObsidianBg = Color(0xFF0B101B)
val GlassCard = Color(0xFF141C2B)
val GlassBorder = Color(0xFF283A56)
val SpecularCyan = Color(0xFF38BDF8)
val ReadyEmerald = Color(0xFF34D399)
val ConfirmAmber = Color(0xFFFBBF24)
val DangerRed = Color(0xFFEF4444)
val TextPrimary = Color(0xFFF1F5F9)
val TextSecondary = Color(0xFF94A3B8)

private val WindoliveDarkColors = darkColorScheme(
    primary = SpecularCyan,
    onPrimary = Color(0xFF06131F),
    secondary = ReadyEmerald,
    background = ObsidianBg,
    onBackground = TextPrimary,
    surface = GlassCard,
    onSurface = TextPrimary,
    surfaceVariant = Color(0xFF1B263B),
    onSurfaceVariant = TextSecondary,
    error = DangerRed,
)

@Composable
fun WindoliveTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = WindoliveDarkColors,
        content = content,
    )
}
