package com.xtc.imageviewer.ui

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

/** Pure AMOLED black, high-contrast monochrome chrome. */
private val XtcColors = darkColorScheme(
    primary = Color.White,
    onPrimary = Color.Black,
    secondary = Color.White,
    onSecondary = Color.Black,
    background = Color.Black,
    onBackground = Color.White,
    surface = Color(0xFF0A0A0A),
    onSurface = Color.White,
    surfaceVariant = Color(0xFF1A1A1A),
    onSurfaceVariant = Color(0xFFBBBBBB),
    error = Color(0xFFFF8A80),
    onError = Color.Black,
)

@Composable
fun XtcTheme(content: @Composable () -> Unit) {
    MaterialTheme(colorScheme = XtcColors, typography = Typography(), content = content)
}
