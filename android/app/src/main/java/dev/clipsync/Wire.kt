package dev.clipsync

import org.json.JSONObject
import java.security.SecureRandom
import java.util.Base64
import javax.crypto.Cipher
import javax.crypto.Mac
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec
import kotlin.math.abs

data class Msg(val from: String, val ts: Long, val kind: String, val text: String)

/** The pairing string and the encrypted message format. Must match wire.rs. */
class Wire(pairing: String) {
    val url: String
    val apiKey: String
    val channel: String
    private val encKey: SecretKeySpec

    init {
        val s = pairing.trim()
        require(s.startsWith(PREFIX)) { "not a clipsync pairing string" }
        val j = JSONObject(String(Base64.getUrlDecoder().decode(s.removePrefix(PREFIX))))
        url = j.getString("url")
        require(url.startsWith("https://") || url.startsWith("http://")) { "bad Supabase URL" }
        apiKey = j.getString("key")
        val secret = Base64.getUrlDecoder().decode(j.getString("secret"))
        require(secret.size == 32) { "pairing secret must be 32 bytes" }
        fun derive(label: String) = Mac.getInstance("HmacSHA256")
            .apply { init(SecretKeySpec(secret, "HmacSHA256")) }.doFinal(label.toByteArray())
        encKey = SecretKeySpec(derive("clipsync v1 encrypt"), "AES")
        channel = derive("clipsync v1 channel").joinToString("") { "%02x".format(it) }
    }

    private fun cipher(mode: Int, nonce: ByteArray) = Cipher.getInstance("AES/GCM/NoPadding").apply {
        init(mode, encKey, GCMParameterSpec(128, nonce))
        updateAAD(channel.toByteArray())
    }

    fun seal(m: Msg): String {
        val nonce = ByteArray(12).also { SecureRandom().nextBytes(it) }
        val json = JSONObject().put("from", m.from).put("ts", m.ts).put("kind", m.kind).put("text", m.text)
        val ct = cipher(Cipher.ENCRYPT_MODE, nonce).doFinal(json.toString().toByteArray())
        return Base64.getEncoder().encodeToString(nonce + ct)
    }

    /** Throws if the message was altered or sealed with another key. */
    fun open(payload: String): Msg {
        val raw = Base64.getDecoder().decode(payload)
        require(raw.size >= 28) { "message too short" }
        val pt = cipher(Cipher.DECRYPT_MODE, raw.copyOf(12)).doFinal(raw, 12, raw.size - 12)
        val j = JSONObject(String(pt))
        return Msg(j.getString("from"), j.getLong("ts"), j.getString("kind"), j.getString("text"))
    }

    companion object {
        const val PREFIX = "clipsync1."
        const val MAX_TEXT = 100_000
    }
}

/** Drops our own messages, repeats, and anything a server could be replaying. */
class Inbox(private val me: String) {
    private val last = HashMap<String, Long>()

    @Synchronized
    fun accept(m: Msg, now: Long): Boolean {
        if (m.from == me || abs(now - m.ts) > 10 * 60_000) return false
        if (m.ts <= (last[m.from] ?: 0)) return false
        last[m.from] = m.ts
        return true
    }
}
