package com.futo.notes.ui

import java.io.File

internal class PickedDeviceFolder(val chosenFolder: File?, defaultFolder: File) {
    val displayFolder: File = chosenFolder ?: defaultFolder
}
