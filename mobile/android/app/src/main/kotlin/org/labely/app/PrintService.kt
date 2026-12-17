package org.labely.app

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import org.labely.app.engine.JobInfo
import org.labely.app.net.localNetworkProblem

/** The print the queue is working on: labels done, labels in all (0 when not known yet) and the printer's address. */
data class PrintActivity(val done: Int, val total: Int, val address: String) {
    companion object {
        /**
         * What [jobs] keep the phone awake for, or null when nothing prints: the job being
         * printed, else the next queued one unless the queue is [paused] (a paused queue starts
         * no job, so it must not hold the phone awake).
         */
        fun of(jobs: List<JobInfo>, paused: Boolean): PrintActivity? {
            val job = jobs.firstOrNull { it.state == "printing" }
                ?: jobs.firstOrNull { it.state == "queued" && !paused }
                ?: return null
            return PrintActivity(job.pagesDone, job.pagesTotal, job.address)
        }
    }
}

/**
 * Keeps a print job running when the app is in the background or the phone is locked (#74,
 * ADR-0045): a `connectedDevice` foreground service with a partial wake lock, so the engine's
 * threads keep writing to the printer. It follows [AppState.printActivity] and stops itself
 * when nothing prints any more.
 */
class PrintService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var watch: Job? = null
    private var wakeLock: PowerManager.WakeLock? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val app = (application as LabelyApplication).state
        try {
            val first = notification(app.printActivity.value)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                startForeground(NOTIFICATION_ID, first, ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE)
            } else {
                startForeground(NOTIFICATION_ID, first)
            }
        } catch (e: RuntimeException) {
            // The system refused (a revoked permission, a start from the background): print
            // without the service, as before.
            stopSelf()
            return START_NOT_STICKY
        }
        if (watch == null) {
            watch = scope.launch {
                app.printActivity.collect { activity ->
                    if (activity == null) {
                        stopSelf()
                    } else {
                        holdAwake()
                        getSystemService(NotificationManager::class.java)?.notify(NOTIFICATION_ID, notification(activity))
                    }
                }
            }
        }
        // A killed process has lost the engine and its jobs: nothing to restart for.
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        scope.cancel()
        wakeLock?.let { if (it.isHeld) it.release() }
        wakeLock = null
        super.onDestroy()
    }

    /** Hold the CPU awake; renewed with every label, so a stalled job lets go after [WAKE_MS]. */
    private fun holdAwake() {
        val lock = wakeLock
            ?: getSystemService(PowerManager::class.java)?.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "labely:print")
                ?.also {
                    it.setReferenceCounted(false)
                    wakeLock = it
                }
        lock?.acquire(WAKE_MS)
    }

    private fun notification(activity: PrintActivity?): Notification {
        // The app's own language before Android 13; from 13 on the system applies it.
        val text = AppLanguage.wrap(this)
        getSystemService(NotificationManager::class.java)?.createNotificationChannel(
            NotificationChannel(CHANNEL, text.getString(R.string.job_printing), NotificationManager.IMPORTANCE_LOW),
        )
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val total = activity?.total ?: 0
        val done = activity?.done ?: 0
        val builder = Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_stat_print)
            .setContentTitle(text.getString(R.string.job_printing))
            .setContentIntent(open)
            .setCategory(Notification.CATEGORY_PROGRESS)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setProgress(total, done, total <= 0)
        if (total > 0) builder.setContentText(text.getString(R.string.printing_progress, done, total))
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) builder.setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE)
        return builder.build()
    }

    companion object {
        private const val CHANNEL = "print"
        private const val NOTIFICATION_ID = 1

        /** Longer than any one label takes. */
        private const val WAKE_MS = 10 * 60 * 1000L

        /**
         * Whether a job on the printer at [address] may run in a `connectedDevice` service. From
         * Android 14 on the system wants a permission for a device connection: a granted
         * Bluetooth one, or `CHANGE_NETWORK_STATE`, which the manifest declares for network
         * printers. A `tcp:` job needs only the local-network permission of Android 17; any
         * other job needs Bluetooth, and without it the screen staying on is the only guard.
         */
        fun allowed(context: Context, address: String): Boolean =
            if (address.startsWith("tcp:")) localNetworkProblem(context, address) == null else bluetoothAllowed(context)

        private fun bluetoothAllowed(context: Context): Boolean =
            Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE ||
                context.checkSelfPermission(Manifest.permission.BLUETOOTH_CONNECT) == PackageManager.PERMISSION_GRANTED ||
                context.checkSelfPermission(Manifest.permission.BLUETOOTH_SCAN) == PackageManager.PERMISSION_GRANTED

        /** Start the service for a job on the printer at [address]. Returns false when it may not run. */
        fun start(context: Context, address: String): Boolean {
            if (!allowed(context, address)) return false
            return try {
                context.startForegroundService(Intent(context, PrintService::class.java))
                true
            } catch (e: RuntimeException) {
                // Android 12+ refuses a start from the background (a job an assistant queued).
                false
            }
        }
    }
}
