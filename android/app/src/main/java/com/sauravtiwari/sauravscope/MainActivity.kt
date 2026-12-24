package com.sauravtiwari.sauravscope

import android.Manifest
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.webkit.MimeTypeMap
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.core.content.FileProvider
import com.sauravtiwari.sauravscope.core.extensionOf
import com.sauravtiwari.sauravscope.ui.DarkColors
import com.sauravtiwari.sauravscope.ui.LightColors
import com.sauravtiwari.sauravscope.ui.LocalColors
import com.sauravtiwari.sauravscope.ui.Root
import java.io.File

/** What the interface needs from other apps and Settings. */
interface Outside {
    fun askFileAccess()
    fun askUsageAccess()
    fun appInfo(pkg: String)
    fun open(path: String)
    fun share(path: String)
    fun copy(text: String)
    fun export(name: String)
}

class MainActivity : ComponentActivity(), Outside {
    private val model: Model by viewModels()
    private val ask = registerForActivityResult(ActivityResultContracts.RequestPermission()) { ok ->
        // After a second refusal Android stops asking, and only Settings can change it.
        if (!ok && !shouldShowRequestPermissionRationale(Manifest.permission.WRITE_EXTERNAL_STORAGE)) appInfo(packageName)
        model.onResume()
    }

    private val save = registerForActivityResult(ActivityResultContracts.CreateDocument("text/csv")) { uri ->
        if (uri != null) model.export(uri)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent {
            val dark = when (model.theme) {
                Theme.SYSTEM -> isSystemInDarkTheme()
                Theme.LIGHT -> false
                Theme.DARK -> true
            }
            LaunchedEffect(dark) {
                val bars = SystemBarStyle.auto(Color.TRANSPARENT, Color.TRANSPARENT) { dark }
                enableEdgeToEdge(bars, bars)
                if (Build.VERSION.SDK_INT >= 29) window.isNavigationBarContrastEnforced = false
            }
            CompositionLocalProvider(LocalColors provides if (dark) DarkColors else LightColors) { Root(model, this) }
        }
    }

    override fun onResume() {
        super.onResume()
        model.onResume()
    }

    private fun launch(vararg options: Intent) {
        for (i in options) try {
            startActivity(i)
            return
        } catch (_: ActivityNotFoundException) {
        } catch (_: SecurityException) {
        }
        model.notice = Notice("No app on this phone can do that.")
    }

    private val self get() = Uri.fromParts("package", packageName, null)

    override fun askFileAccess() {
        if (Build.VERSION.SDK_INT >= 30) launch(
            Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, self),
            Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION),
        ) else ask.launch(Manifest.permission.WRITE_EXTERNAL_STORAGE)
    }

    override fun askUsageAccess() =
        launch(Intent(Settings.ACTION_USAGE_ACCESS_SETTINGS, self), Intent(Settings.ACTION_USAGE_ACCESS_SETTINGS))

    override fun appInfo(pkg: String) =
        launch(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", pkg, null)))

    private fun lend(path: String, action: String): Intent? = try {
        val file = File(path)
        val uri = FileProvider.getUriForFile(this, "$packageName.files", file)
        val type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(extensionOf(file.name)) ?: "application/octet-stream"
        Intent(action).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION).apply {
            if (action == Intent.ACTION_SEND) {
                setType(type).putExtra(Intent.EXTRA_STREAM, uri)
                clipData = ClipData.newRawUri(null, uri)
            } else setDataAndType(uri, type)
        }
    } catch (_: IllegalArgumentException) {
        model.notice = Notice("This file cannot be handed to another app.")
        null
    }

    override fun open(path: String) { lend(path, Intent.ACTION_VIEW)?.let { launch(it) } }
    override fun share(path: String) { lend(path, Intent.ACTION_SEND)?.let { launch(Intent.createChooser(it, null)) } }

    override fun export(name: String) = try {
        save.launch(name)
    } catch (_: ActivityNotFoundException) {
        model.notice = Notice("No app on this phone can do that.")
    }

    override fun copy(text: String) {
        getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("Path", text))
        // Newer versions of Android show their own confirmation.
        if (Build.VERSION.SDK_INT < 33) model.notice = Notice("Path copied")
    }
}
