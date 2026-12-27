package dev.clipsync

import android.annotation.SuppressLint import android.annotation.TargetApi
import android.content.AttributionSource
import android.content.ClipboardManager
import android.content.Context
import android.content.ContextWrapper
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.Process
import kotlin.system.exitProcess

/**
 * Runs inside a process Shizuku starts as the `shell` user, which Android lets read the
 * clipboard in the background. The app itself isn't allowed to.
 */
class ClipShell(context: Context) : IClipShell.Stub() {
    private val clipboard = shellClipboard(context)
    private var listener: IClipListener? = null

    init {
        clipboard.addPrimaryClipChangedListener {
            // Check the description first: reading the text makes Android show a "pasted" notice.
            val about = clipboard.primaryClipDescription ?: return@addPrimaryClipChangedListener
            if (about.label == LABEL) return@addPrimaryClipChangedListener // we put it there
            // Set by password managers.
            if (about.extras?.getBoolean(SENSITIVE) == true) return@addPrimaryClipChangedListener
            val text = clipboard.primaryClip?.getItemAt(0)?.text?.toString() ?: return@addPrimaryClipChangedListener
            if (text.length in 1..Wire.MAX_TEXT) runCatching { listener?.onCopied(text) }
        }
    }

    override fun watch(l: IClipListener) { listener = l }

    override fun destroy() = exitProcess(0)

    companion object {
        const val LABEL = "clipsync"
        const val SENSITIVE = "android.content.extra.IS_SENSITIVE"

        /** A ClipboardManager that identifies itself as com.android.shell, as scrcpy does. */
        @SuppressLint("DiscouragedPrivateApi", "SoonBlockedPrivateApi", "PrivateApi")
        private fun shellClipboard(base: Context): ClipboardManager {
            val shell = object : ContextWrapper(base) {
                override fun getPackageName() = "com.android.shell"
                override fun getOpPackageName() = "com.android.shell"
                override fun getAttributionTag(): String? = null
                @TargetApi(Build.VERSION_CODES.S)
                override fun getAttributionSource() =
                    AttributionSource.Builder(Process.myUid()).setPackageName("com.android.shell").build()
            }
            return ClipboardManager::class.java
                .getDeclaredConstructor(Context::class.java, Handler::class.java)
                .apply { isAccessible = true }
                .newInstance(shell, Handler(Looper.getMainLooper()))
        }
    }
}
