package com.futo.notes.ui.settings.appicon

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.drawable.AdaptiveIconDrawable
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.core.content.res.ResourcesCompat

// Draws the layers itself: AdaptiveIconDrawable.draw applies the device's launcher mask,
// which on some devices cuts inside the circle. Each 108dp layer overhangs the 72dp
// viewport by a quarter of it on every side.
private fun drawAdaptiveLayers(icon: AdaptiveIconDrawable, sizePixels: Int): Bitmap {
    val bitmap = Bitmap.createBitmap(sizePixels, sizePixels, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(bitmap)
    val bleed = sizePixels / 4
    for (layer in listOfNotNull(icon.background, icon.foreground)) {
        layer.setBounds(-bleed, -bleed, sizePixels + bleed, sizePixels + bleed)
        layer.draw(canvas)
    }
    return bitmap
}

@Composable
fun AppIconLauncherImage(icon: AppIcon, size: Dp, modifier: Modifier = Modifier) {
    val resources = LocalContext.current.resources
    val sizePixels = with(LocalDensity.current) { size.roundToPx() }
    val bitmap = remember(icon, sizePixels) {
        val drawable = ResourcesCompat.getDrawable(resources, icon.launcherIcon, null) as? AdaptiveIconDrawable
        checkNotNull(drawable) { "Launcher icon is not an adaptive icon: ${icon.id}" }
        drawAdaptiveLayers(drawable, sizePixels).asImageBitmap()
    }
    Image(bitmap, contentDescription = null, modifier = modifier.size(size).clip(CircleShape))
}
