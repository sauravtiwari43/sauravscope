package com.sauravtiwari.sauravscope

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import com.sauravtiwari.sauravscope.core.*
import java.io.File
import kotlin.concurrent.thread

/** Looks at free space a few times a day and tells once when a volume gets full. */
class WatchJob : JobService() {
    @Volatile private var scanner: Scanner? = null

    override fun onStartJob(params: JobParameters): Boolean {
        thread(name = "watch", isDaemon = true) {
            try { check(this) { scanner = it } } finally { jobFinished(params, false) }
        }
        return true
    }

    override fun onStopJob(params: JobParameters): Boolean {
        scanner?.cancel()
        return false
    }

    companion object {
        private const val ID = 1
        private const val CHANNEL = "space"

        fun set(c: Context, on: Boolean) {
            val jobs = c.getSystemService(JobScheduler::class.java)
            if (!on) return jobs.cancel(ID)
            if (jobs.getPendingJob(ID) != null) return
            jobs.schedule(
                JobInfo.Builder(ID, ComponentName(c, WatchJob::class.java)).setPeriodic(6 * 3_600_000L).setPersisted(true).build(),
            )
        }

        private fun check(c: Context, started: (Scanner) -> Unit) {
            // A warning nobody can see must not count as given.
            if (!c.getSystemService(NotificationManager::class.java).areNotificationsEnabled()) return
            val told = c.getSharedPreferences("watch", 0)
            for (v in Storage.volumes(c)) {
                val (warn, level) = nextLevel(told.getInt(v.dir.path, 0), v.total, v.free)
                told.edit().putInt(v.dir.path, level).apply()
                if (warn) tell(c, v, whatGrew(c, v, started))
            }
        }

        /** Compares with an earlier scan, if there is one. */
        private fun whatGrew(c: Context, v: Volume, started: (Scanner) -> Unit): String? {
            if (!Storage.hasFileAccess(c)) return null
            val s = openSession(c, Place(v.name, v.dir, v))
            val history = History(File(c.filesDir, "history"))
            val now = Model.now()
            val time = reference(history.times(s.historyKey), now) ?: return null
            val past = history.load(s.historyKey, time) ?: return null
            started(s.scanner)
            s.finish(c)
            if (s.scanner.cancelled) return null
            return compare(s.tree, ROOT, past, Metric.ON_DISK)?.let { growth(it, time, now) }
        }

        private fun tell(c: Context, v: Volume, grew: String?) {
            val nm = c.getSystemService(NotificationManager::class.java)
            nm.createNotificationChannel(NotificationChannel(CHANNEL, "Low space", NotificationManager.IMPORTANCE_DEFAULT))
            val text = listOfNotNull("${formatBytes(v.free)} free of ${formatBytes(v.total)}.", grew).joinToString(" ")
            val open = Intent(c, MainActivity::class.java).setAction(MainActivity.CHANGES).putExtra("volume", v.dir.path)
            nm.notify(
                v.dir.path.hashCode(),
                Notification.Builder(c, CHANNEL).setSmallIcon(R.drawable.ic_small).setContentTitle("${v.name} is nearly full").setContentText(text)
                    .setStyle(Notification.BigTextStyle().bigText(text)).setAutoCancel(true)
                    .setContentIntent(PendingIntent.getActivity(c, v.dir.path.hashCode(), open, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)).build(),
            )
        }
    }
}
