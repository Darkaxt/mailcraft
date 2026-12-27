// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//
// The fork: the app's side of a sign-in page that comes back to a port of the phone itself.
package work.mailcraft.android

import android.app.Activity
import android.app.PendingIntent
import android.app.Service
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.SystemClock
import androidx.core.app.NotificationCompat
import java.lang.ref.WeakReference

/**
 * The window a sign-in's page opens over. While the page is in front the app is kept awake
 * ([SignInWaitService]): Android freezes a program that has been out of sight for about a minute, and
 * a frozen one would leave the browser waiting for its answer. When the sign-in is over the window
 * comes forward again, which closes the browser's tab above it.
 */
internal class SignInWindow(private val context: Context, private val foreground: () -> Activity?) {
    /** The words of the waiting notification; set once the core can give them. */
    @Volatile
    var words: () -> String = { "" }

    /** The window the page was opened from; null when no page is open. */
    @Volatile
    private var opener: WeakReference<Activity>? = null

    /** A page is about to open: gives the window to open it from, null when there is none. */
    fun pageOpening(): Activity? {
        // (A sign-in that asks a second time does so while its first page still covers the window.)
        val from = foreground() ?: opener?.get()?.takeUnless { it.isFinishing || it.isDestroyed }
        opener = WeakReference(from)
        // (Refused, the sign-in still works for as long as the system leaves the app awake.)
        runCatching { context.startService(service().putExtra(SignInWaitService.WORDS, words())) }
        return from
    }

    /**
     * The browser came back; the tokens are fetched next, over the network. The system keeps an app that
     * has been behind the browser for longer than [SignInWaitService] runs off the network, so the window
     * comes forward first, and this waits until it is there. (Where the system leaves the browser in front,
     * its page asks the owner to close it: that is waited for as well, for a while.) Not on the main thread.
     */
    fun pageReturned() {
        if (foreground() == null) runCatching { bringForward(opener?.get()) }
        val until = SystemClock.elapsedRealtime() + RETURN_MILLIS
        while (foreground() == null && !SignInWaitService.running && SystemClock.elapsedRealtime() < until) {
            Thread.sleep(POLL_MILLIS)
        }
    }

    /** The sign-in is over, however it ended. */
    fun pageDone() {
        val from = opener ?: return
        opener = null
        if (foreground() == null) runCatching { bringForward(from.get()) }
        runCatching { context.stopService(service()) }
    }

    /** The same window, with what lies over it in its task closed; nothing else of it changes. */
    private fun bringForward(window: Activity?) {
        val intent = Intent(context, MainActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)
        if (window != null && !window.isFinishing && !window.isDestroyed) {
            window.startActivity(intent)
        } else {
            context.startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        }
    }

    private fun service() = Intent(context, SignInWaitService::class.java)

    private companion object {
        const val RETURN_MILLIS = 2 * 60 * 1000L
        const val POLL_MILLIS = 50L
    }
}

/**
 * Keeps the process awake while a sign-in's page is open, for a few minutes at most, and does nothing
 * else. The sign-in itself goes on waiting after that, for as long as the system leaves the app awake.
 */
class SignInWaitService : Service() {
    private val limit = Handler(Looper.getMainLooper())

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val open = PendingIntent.getActivity(
            this,
            0,
            Intent.makeMainActivity(ComponentName(this, MainActivity::class.java)),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val notification = NotificationCompat.Builder(this, CHANNEL_MAIL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(getString(R.string.app_name))
            .setContentText(intent?.getStringExtra(WORDS).orEmpty())
            .setContentIntent(open)
            .setSilent(true)
            .setOngoing(true)
            .build()
        try {
            startForeground(NOTIFICATION, notification)
            running = true
            // (Before Android 14 the system sets a short service no limit: the same one is kept here.)
            limit.removeCallbacksAndMessages(null)
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                limit.postDelayed({ stopSelf(startId) }, LIMIT_MILLIS)
            }
        } catch (_: IllegalStateException) {
            // The app left the screen before this ran: the system no longer allows it.
            stopSelf()
        }
        return START_NOT_STICKY
    }

    /** The system's limit for a short service (Android 14 and later); not stopping would be an error. */
    override fun onTimeout(startId: Int) {
        running = false
        stopSelf()
    }

    override fun onDestroy() {
        running = false
        limit.removeCallbacksAndMessages(null)
        super.onDestroy()
    }

    internal companion object {
        const val WORDS = "words"

        /** It holds the app awake now, and so on the network. */
        @Volatile
        var running = false
            private set

        private const val NOTIFICATION = 0x51
        private const val LIMIT_MILLIS = 3 * 60 * 1000L
    }
}
