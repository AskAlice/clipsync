package dev.clipsync

import android.content.Context
import java.util.UUID

class Store(context: Context) {
    private val prefs = context.applicationContext.getSharedPreferences("clipsync", Context.MODE_PRIVATE)

    var pairing: String?
        get() = prefs.getString("pairing", null)
        set(v) = prefs.edit().putString("pairing", v).apply()

    var enabled: Boolean
        get() = prefs.getBoolean("enabled", true)
        set(v) = prefs.edit().putBoolean("enabled", v).apply()

    val deviceId: String
        get() = prefs.getString("id", null)
            ?: UUID.randomUUID().toString().also { prefs.edit().putString("id", it).commit() }
}
