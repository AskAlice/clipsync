package dev.clipsync

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.provider.Telephony
import android.util.Log
import kotlin.concurrent.thread

class SmsReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != Telephony.Sms.Intents.SMS_RECEIVED_ACTION) return
        val store = Store(context)
        val pairing = store.pairing
        if (pairing == null || !store.enabled) return
        val sms = Telephony.Sms.Intents.getMessagesFromIntent(intent).joinToString("") { it.messageBody.orEmpty() }
        val code = Otp.find(sms) ?: return
        val done = goAsync()
        thread {
            try {
                val wire = Wire(pairing)
                val payload = wire.seal(Msg(store.deviceId, System.currentTimeMillis(), "otp", code))
                runCatching { Net(wire).push(payload) }.recoverCatching { Net(wire).push(payload) }
                    .onFailure { Log.w("clipsync", "could not send code: ${it.message}") }
            } finally {
                done.finish()
            }
        }
    }
}

class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) = SyncService.start(context)
}

/** Copied text from the modified FUTO keyboard. The manifest limits senders to our signing key. */
class KeyboardReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        SyncService.running?.copied(intent.getStringExtra("text") ?: return)
    }
}
