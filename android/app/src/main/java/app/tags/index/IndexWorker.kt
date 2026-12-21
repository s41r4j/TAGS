package app.tags.index

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.provider.MediaStore
import androidx.core.app.NotificationCompat
import androidx.work.BackoffPolicy
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.ExistingWorkPolicy
import androidx.work.ForegroundInfo
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import app.tags.MainActivity
import app.tags.R
import app.tags.TagsApp
import kotlinx.coroutines.Job
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch
import java.util.concurrent.TimeUnit

/** Runs the indexer in the background, with a progress notification while it works. */
class IndexWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    companion object {
        private const val NAME = "index"
        private const val PERIODIC = "index-periodic"
        private const val WATCH = "index-watch"
        private const val CHANNEL = "indexing"
        private const val NOTIFICATION = 1

        private fun constraints(context: Context): Constraints {
            val s = TagsApp.get(context).settings
            return Constraints.Builder()
                .setRequiresBatteryNotLow(true)
                .setRequiresCharging(s.onlyCharging)
                .build()
        }

        /** Index now (or as soon as the conditions allow). */
        fun start(context: Context, replace: Boolean = false, afterCurrent: Boolean = false) {
            val req = OneTimeWorkRequestBuilder<IndexWorker>().setConstraints(constraints(context))
                .setBackoffCriteria(BackoffPolicy.LINEAR, 5, TimeUnit.MINUTES).build()
            WorkManager.getInstance(context).enqueueUniqueWork(
                NAME, when {
                    replace -> ExistingWorkPolicy.REPLACE
                    afterCurrent -> ExistingWorkPolicy.APPEND_OR_REPLACE
                    else -> ExistingWorkPolicy.KEEP
                }, req,
            )
        }

        fun stop(context: Context) {
            WorkManager.getInstance(context).cancelUniqueWork(NAME)
        }

        /** Keep the library current: a check every few hours, and one whenever photos or
         *  videos are added (a MediaStore change). */
        fun schedule(context: Context) {
            val wm = WorkManager.getInstance(context)
            wm.enqueueUniquePeriodicWork(
                PERIODIC, ExistingPeriodicWorkPolicy.UPDATE,
                PeriodicWorkRequestBuilder<IndexWorker>(6, TimeUnit.HOURS).setConstraints(constraints(context))
                .setBackoffCriteria(BackoffPolicy.LINEAR, 5, TimeUnit.MINUTES).build(),
            )
            watch(context)
        }

        fun watch(context: Context) {
            val c = Constraints.Builder()
                .addContentUriTrigger(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, true)
                .addContentUriTrigger(MediaStore.Video.Media.EXTERNAL_CONTENT_URI, true)
                .setTriggerContentUpdateDelay(20, TimeUnit.SECONDS)
                .setTriggerContentMaxDelay(2, TimeUnit.MINUTES)
                .build()
            WorkManager.getInstance(context).enqueueUniqueWork(
                WATCH, ExistingWorkPolicy.REPLACE,
                OneTimeWorkRequestBuilder<WatchWorker>().setConstraints(c).build(),
            )
        }

        fun channel(context: Context) {
            val nm = context.getSystemService(NotificationManager::class.java)
            nm.createNotificationChannel(
                NotificationChannel(CHANNEL, "Indexing", NotificationManager.IMPORTANCE_LOW).apply {
                    description = "Progress while Tags tags your photos and reads their text"
                    setShowBadge(false)
                },
            )
        }
    }

    private fun info(p: Progress): ForegroundInfo {
        val open = PendingIntent.getActivity(
            applicationContext, 0, Intent(applicationContext, MainActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE,
        )
        val left = p.toTag + p.toRead
        val text = when (p.phase) {
            Progress.Phase.Scanning -> "Looking for new photos"
            Progress.Phase.Tagging -> "Tagging · ${p.toTag} to go"
            Progress.Phase.Reading -> "Reading text in pictures · ${p.toRead} to go"
            Progress.Phase.Checking -> "Checking for hidden content · ${p.toCheck} to go"
            else -> "Getting ready"
        }
        val n = NotificationCompat.Builder(applicationContext, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle("Tags is indexing on your phone")
            .setContentText(text)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setSilent(true)
            .setContentIntent(open)
            .setProgress(if (p.total > 0) p.total * 2 else 0, if (p.total > 0) (p.total * 2 - left).coerceAtLeast(0) else 0, p.total == 0)
            .build()
        return ForegroundInfo(NOTIFICATION, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
    }

    override suspend fun getForegroundInfo(): ForegroundInfo = info(Indexer.progress.value)

    override suspend fun doWork(): Result = coroutineScope {
        channel(applicationContext)
        // A foreground notification lets indexing run past the usual few minutes. Android
        // refuses it when the app is in the background; the work then runs in shorter turns.
        var notify: Job? = null
        try {
            setForeground(info(Indexer.progress.value))
            notify = launch {
                var last = 0L
                Indexer.progress.collectLatest { p ->
                    val now = System.currentTimeMillis()
                    if (now - last > 1500 && p.busy) {
                        last = now
                        runCatching { setForeground(info(p)) }
                    }
                }
            }
        } catch (_: Throwable) {
        }
        val finished = try {
            Indexer.run(applicationContext) { isStopped }
        } finally {
            notify?.cancel()
        }
        if (finished) Result.success() else Result.retry()
    }
}

/** Fires when MediaStore changes: starts indexing and waits for the next change. */
class WatchWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    override suspend fun doWork(): Result {
        Indexer.mediaChanged()
        IndexWorker.start(applicationContext)
        IndexWorker.watch(applicationContext)
        return Result.success()
    }
}
