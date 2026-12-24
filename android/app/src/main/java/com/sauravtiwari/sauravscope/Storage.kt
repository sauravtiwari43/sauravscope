package com.sauravtiwari.sauravscope

import android.Manifest
import android.app.AppOpsManager
import android.app.usage.StorageStatsManager
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import android.os.Environment
import android.os.Process
import android.os.StatFs
import android.os.storage.StorageManager
import android.system.Os
import android.system.OsConstants
import com.sauravtiwari.sauravscope.core.Entry
import com.sauravtiwari.sauravscope.core.Flag
import com.sauravtiwari.sauravscope.core.Listed
import com.sauravtiwari.sauravscope.core.Lister
import java.io.File

/** Reads names and attributes only. Links are reported, never followed. */
object AndroidLister : Lister {
    override fun list(path: String): List<Listed>? = File(path).list()?.mapNotNull { name ->
        try {
            val s = Os.lstat("$path/$name")
            Listed(
                name,
                isDir = OsConstants.S_ISDIR(s.st_mode),
                isLink = OsConstants.S_ISLNK(s.st_mode),
                size = s.st_size,
                alloc = s.st_blocks * 512,
                mtime = s.st_mtime.coerceIn(0, Int.MAX_VALUE.toLong()).toInt(),
                fileId = if (s.st_nlink > 1) s.st_dev to s.st_ino else null,
            )
        } catch (_: Exception) {
            null // Deleted since the folder was read.
        }
    }
}

class Volume(val name: String, val dir: File, val primary: Boolean, val total: Long, val free: Long) {
    val used get() = total - free
}

/** App, data and cache bytes. Cache is part of data. */
class AppSize(val code: Long, val data: Long, val cache: Long)

object Storage {
    fun hasFileAccess(c: Context) =
        if (Build.VERSION.SDK_INT >= 30) Environment.isExternalStorageManager()
        else c.checkSelfPermission(Manifest.permission.WRITE_EXTERNAL_STORAGE) == PackageManager.PERMISSION_GRANTED

    @Suppress("DEPRECATION")
    fun hasUsageAccess(c: Context) = c.getSystemService(AppOpsManager::class.java)
        .checkOpNoThrow(AppOpsManager.OPSTR_GET_USAGE_STATS, Process.myUid(), c.packageName) == AppOpsManager.MODE_ALLOWED

    fun volumes(c: Context): List<Volume> {
        val sm = c.getSystemService(StorageManager::class.java)
        return c.getExternalFilesDirs(null).filterNotNull().mapIndexedNotNull { i, own ->
            // The app's own folder is <volume>/Android/data/<package>/files.
            val dir = File(own.path.substringBefore("/Android/data/"))
            try {
                val stat = StatFs(dir.path)
                val name = if (i == 0) "Internal storage" else sm.getStorageVolume(dir)?.getDescription(c) ?: "SD card"
                Volume(name, dir, i == 0, stat.totalBytes, stat.availableBytes)
            } catch (_: Exception) {
                null
            }
        }
    }

    /**
     * Installed apps as tree entries. [already] is what the scan found in shared
     * storage for a package, which Android counts as the app's data too.
     */
    fun apps(c: Context, sizes: MutableMap<String, AppSize>, already: (String) -> Long): List<Entry> {
        val pm = c.packageManager
        val stats = c.getSystemService(StorageStatsManager::class.java)
        return pm.getInstalledApplications(0).mapNotNull { app ->
            try {
                val s = stats.queryStatsForPackage(app.storageUuid, app.packageName, Process.myUserHandle())
                val total = maxOf(0, s.appBytes + s.dataBytes - already(app.packageName))
                if (total == 0L) return@mapNotNull null
                sizes[app.packageName] = AppSize(s.appBytes, s.dataBytes, s.cacheBytes)
                Entry(pm.getApplicationLabel(app).toString(), Flag.APP, total, total, key = app.packageName)
            } catch (_: Exception) {
                null
            }
        }
    }
}
