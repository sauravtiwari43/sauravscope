package com.sauravtiwari.sauravscope

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageInstaller
import android.os.Build
import com.sauravtiwari.sauravscope.core.Listing
import com.sauravtiwari.sauravscope.core.Release
import com.sauravtiwari.sauravscope.core.pickRelease
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import javax.net.ssl.HttpsURLConnection

/**
 * Finds, downloads and installs a newer version from the project's GitHub page.
 * Nothing here runs unless the person asks, and Android asks them once more
 * before it installs anything.
 */
object Updater {
    private const val LATEST = "https://api.github.com/repos/sauravtiwari43/sauravscope/releases/latest"
    private const val STATUS = "com.sauravtiwari.sauravscope.INSTALL_STATUS"

    private fun connect(url: String): HttpURLConnection {
        val c = URL(url).openConnection() as HttpsURLConnection
        c.connectTimeout = 15_000
        c.readTimeout = 30_000
        c.setRequestProperty("User-Agent", "SauravScope")
        if (c.responseCode != 200) throw IOException(if (c.responseCode == 403) "GitHub is busy. Try again in an hour." else "GitHub answered with ${c.responseCode}.")
        return c
    }

    fun latest(): Release {
        val c = connect(LATEST)
        try {
            val j = JSONObject(c.inputStream.bufferedReader().use { it.readText() })
            val files = j.getJSONArray("assets")
            val list = List(files.length()) { files.getJSONObject(it) }
                .map { Listing(it.getString("name"), it.getString("browser_download_url"), it.getLong("size"), it.optString("digest")) }
            return pickRelease(j.getString("tag_name"), j.optString("body"), list) ?: throw IOException("The version could not be read.")
        } catch (_: org.json.JSONException) {
            throw IOException("GitHub's answer could not be read.")
        } finally { c.disconnect() }
    }

    /** Fetches the file and keeps it only if size and checksum are the listed ones. */
    fun download(c: Context, r: Release, stopped: () -> Boolean, progress: (Float) -> Unit): File {
        val file = File(c.cacheDir, "update.apk")
        val con = connect(r.url!!)
        try {
            val sum = MessageDigest.getInstance("SHA-256")
            var got = 0L
            con.inputStream.use { from ->
                file.outputStream().use { to ->
                    val b = ByteArray(1 shl 16)
                    while (true) {
                        if (stopped()) throw IOException("Stopped.")
                        val n = from.read(b)
                        if (n < 0) break
                        got += n
                        if (got > r.size) break
                        to.write(b, 0, n)
                        sum.update(b, 0, n)
                        progress(got.toFloat() / r.size)
                    }
                }
            }
            if (got != r.size || sum.digest().joinToString("") { "%02x".format(it) } != r.sha256) throw IOException("The download is damaged. Nothing was changed.")
            return file
        } catch (e: IOException) {
            file.delete()
            throw e
        } finally { con.disconnect() }
    }

    /** Hands the file to Android. [failed] gets a reason if it is not installed. */
    fun install(c: Context, file: File, failed: (String) -> Unit) {
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(context: Context, i: Intent) {
                when (i.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
                    PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                        @Suppress("DEPRECATION")
                        val ask = if (Build.VERSION.SDK_INT >= 33) i.getParcelableExtra(Intent.EXTRA_INTENT, Intent::class.java) else i.getParcelableExtra(Intent.EXTRA_INTENT)
                        if (ask != null) context.startActivity(ask.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                        return
                    }
                    PackageInstaller.STATUS_SUCCESS -> {}
                    PackageInstaller.STATUS_FAILURE_ABORTED -> failed("The update was not installed.")
                    PackageInstaller.STATUS_FAILURE_CONFLICT, PackageInstaller.STATUS_FAILURE_INCOMPATIBLE ->
                        failed("Android refused the update. This copy of the app was signed with a different key, so install the new one by hand.")
                    else -> failed("Android could not install the update. ${i.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE).orEmpty()}")
                }
                file.delete()
                context.unregisterReceiver(this)
            }
        }
        if (Build.VERSION.SDK_INT >= 33) c.registerReceiver(receiver, IntentFilter(STATUS), Context.RECEIVER_NOT_EXPORTED)
        else @Suppress("UnspecifiedRegisterReceiverFlag") c.registerReceiver(receiver, IntentFilter(STATUS))
        val installer = c.packageManager.packageInstaller
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply { setAppPackageName(c.packageName) }
        val id = installer.createSession(params)
        installer.openSession(id).use { s ->
            s.openWrite("update", 0, file.length()).use { out -> file.inputStream().use { it.copyTo(out) }; s.fsync(out) }
            // The system fills in the answer, so this one has to be mutable. It names this app only.
            val flags = PendingIntent.FLAG_UPDATE_CURRENT or if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0
            s.commit(PendingIntent.getBroadcast(c, id, Intent(STATUS).setPackage(c.packageName), flags).intentSender)
        }
    }
}
