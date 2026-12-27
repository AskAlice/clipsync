package dev.clipsync

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.ClipData
import android.content.ClipboardManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.ServiceConnection
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.Network
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PersistableBundle
import android.provider.Settings
import android.util.Log
import rikka.shizuku.Shizuku
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicReference

class SyncService : Service() {
    private val main = Handler(Looper.getMainLooper())
    private val io = Executors.newSingleThreadExecutor()
    private val outgoing = AtomicReference<Msg?>()
    private lateinit var clipboard: ClipboardManager
    private lateinit var id: String
    private lateinit var inbox: Inbox
    private var wire: Wire? = null
    private var net: Net? = null
    private var live: Live? = null
    private var pairing: String? = null
    private var bound = false

    /** Last text seen in either direction, so a received clip isn't sent straight back. */
    @Volatile private var last: String? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        running = this
        clipboard = getSystemService(ClipboardManager::class.java)
        id = Store(this).deviceId
        inbox = Inbox(id)
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel("sync", "Sync status", NotificationManager.IMPORTANCE_LOW))
        registerReceiver(screenOn, IntentFilter(Intent.ACTION_SCREEN_ON))
        getSystemService(ConnectivityManager::class.java).registerDefaultNetworkCallback(network, main)
        Shizuku.addBinderReceivedListenerSticky(shizukuUp)
        Shizuku.addBinderDeadListener(shizukuDown)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val type = if (Build.VERSION.SDK_INT >= 34) ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE else 0
        startForeground(1, notification(), type)
        val p = Store(this).pairing
        if (p == null) { stopSelf(); return START_NOT_STICKY }
        if (p != pairing) {
            pairing = p
            val w = Wire(p)
            wire = w
            net = Net(w)
            live?.close()
            live = Live(w, ::receive, ::pull) { server = it; refresh() }.also { it.connect() }
        }
        bindShell()
        return START_STICKY
    }

    override fun onDestroy() {
        live?.close()
        unregisterReceiver(screenOn)
        getSystemService(ConnectivityManager::class.java).unregisterNetworkCallback(network)
        Shizuku.removeBinderReceivedListener(shizukuUp)
        Shizuku.removeBinderDeadListener(shizukuDown)
        if (bound) runCatching { Shizuku.unbindUserService(shellArgs(), shell, true) }
        main.removeCallbacksAndMessages(null)
        io.shutdown()
        server = "Stopped"
        shellCopying = false
        running = null
        super.onDestroy()
    }

    // --- phone to computer ---

    private val onCopied = object : IClipListener.Stub() {
        override fun onCopied(text: String) = copied(text)
    }

    /** Called by Shizuku's watcher and by the FUTO keyboard. With both active, the repeat is dropped. */
    @Synchronized
    fun copied(text: String) {
        if (text == last || text.toByteArray().size > Wire.MAX_TEXT) return
        last = text
        outgoing.set(Msg(id, System.currentTimeMillis(), "clip", text))
        runCatching { io.execute(::sendNewest) }
    }

    private fun sendNewest() {
        for (attempt in 1..5) {
            val m = outgoing.get() ?: return
            try {
                net!!.push(wire!!.seal(m))
                outgoing.compareAndSet(m, null)
                return
            } catch (e: Exception) {
                Log.w(TAG, "send failed ($attempt/5): ${e.message}")
                try { Thread.sleep(1000L shl attempt) } catch (_: InterruptedException) { return }
            }
        }
        outgoing.set(null)
    }

    private val shell = object : ServiceConnection {
        override fun onServiceConnected(name: ComponentName, binder: IBinder) {
            runCatching { IClipShell.Stub.asInterface(binder).watch(onCopied) }
                .onSuccess { shellCopying = true }
                .onFailure { Log.w(TAG, "clipboard watcher failed: ${it.message}") }
            refresh()
        }

        override fun onServiceDisconnected(name: ComponentName) {
            bound = false
            shellCopying = false
            refresh()
            main.postDelayed(::bindShell, 3000)
        }
    }

    private val shizukuUp = Shizuku.OnBinderReceivedListener { bindShell() }
    private val shizukuDown = Shizuku.OnBinderDeadListener { main.post { bound = false; shellCopying = false; refresh() } }

    private fun shellArgs() = Shizuku.UserServiceArgs(ComponentName(this, ClipShell::class.java))
        .daemon(false).processNameSuffix("clipboard").tag("clipboard").version(VERSION)

    private fun bindShell() {
        if (bound || !shizukuReady()) return
        bound = true
        runCatching { Shizuku.bindUserService(shellArgs(), shell) }.onFailure {
            bound = false
            Log.w(TAG, "Shizuku bind failed: ${it.message}")
        }
    }

    // --- computer to phone ---

    private fun pull() {
        val n = net ?: return
        runCatching {
            io.execute {
                runCatching { n.pull() }
                    .onSuccess { p -> if (p != null) main.post { receive(p) } }
                    .onFailure { Log.w(TAG, "could not fetch latest clip: ${it.message}") }
            }
        }
    }

    private fun receive(payload: String) {
        val m = runCatching { wire!!.open(payload) }.getOrElse { Log.w(TAG, "ignored a message that failed to decrypt"); return }
        if (!inbox.accept(m, System.currentTimeMillis())) return
        last = m.text
        val clip = ClipData.newPlainText(ClipShell.LABEL, m.text)
        if (m.kind == "otp") clip.description.extras = PersistableBundle().apply { putBoolean(ClipShell.SENSITIVE, true) }
        clipboard.setPrimaryClip(clip)
    }

    private val screenOn = object : BroadcastReceiver() {
        override fun onReceive(c: Context, i: Intent) { live?.ensureFresh() }
    }

    private val network = object : ConnectivityManager.NetworkCallback() {
        private var current: Network? = null
        override fun onAvailable(n: Network) {
            if (current != null && current != n || server.startsWith("Offline")) live?.connect()
            current = n
        }
    }

    // --- status ---

    private fun refresh() = getSystemService(NotificationManager::class.java).notify(1, notification())

    private fun notification(): Notification = Notification.Builder(this, "sync")
        .setSmallIcon(R.drawable.ic_clip)
        .setContentTitle(server)
        .setContentText(if (copying(this)) "Syncing both ways" else "Copies on this phone aren't sent yet. Tap to fix.")
        .setContentIntent(PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE))
        .setOngoing(true)
        .build()

    companion object {
        private const val TAG = "clipsync"
        private const val VERSION = 2 // bump when ClipShell changes

        @Volatile var server = "Stopped"; private set
        @Volatile private var shellCopying = false
        @Volatile var running: SyncService? = null; private set

        /** Android lets only the current keyboard and the shell user watch the clipboard. */
        fun copying(context: Context) = shellCopying || keyboardActive(context)

        fun keyboardActive(context: Context) =
            Settings.Secure.getString(context.contentResolver, Settings.Secure.DEFAULT_INPUT_METHOD)
                .orEmpty().startsWith("org.futo.inputmethod.latin.clipsync/")

        fun shizukuReady() = runCatching {
            Shizuku.pingBinder() && Shizuku.checkSelfPermission() == PackageManager.PERMISSION_GRANTED
        }.getOrDefault(false)

        fun start(context: Context) {
            val s = Store(context)
            if (s.pairing != null && s.enabled) context.startForegroundService(Intent(context, SyncService::class.java))
        }
    }
}
