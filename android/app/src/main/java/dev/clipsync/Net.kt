package dev.clipsync

import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import org.json.JSONObject
import org.json.JSONTokener
import java.io.IOException
import java.util.concurrent.TimeUnit

/** Supabase over HTTP: store and fetch the latest encrypted clip. Blocking. */
class Net(private val wire: Wire) {
    private fun rpc(fn: String, body: JSONObject): String {
        val req = Request.Builder().url("${wire.url}/rest/v1/rpc/$fn").header("apikey", wire.apiKey)
            .post(body.toString().toRequestBody("application/json".toMediaType())).build()
        http.newCall(req).execute().use {
            if (!it.isSuccessful) throw IOException("Supabase answered ${it.code}")
            return it.body.string()
        }
    }

    fun push(payload: String) { rpc("push_clip", JSONObject().put("channel", wire.channel).put("payload", payload)) }

    fun pull(): String? =
        JSONTokener(rpc("pull_clip", JSONObject().put("channel", wire.channel))).nextValue() as? String

    companion object {
        val http: OkHttpClient = OkHttpClient.Builder().callTimeout(15, TimeUnit.SECONDS).build()
    }
}

/** Live clips over Supabase Realtime. Everything here runs on the main thread. */
class Live(
    private val wire: Wire,
    private val onPayload: (String) -> Unit,
    private val onJoined: () -> Unit,
    private val onStatus: (String) -> Unit,
) {
    private val main = Handler(Looper.getMainLooper())
    private val topic = "realtime:clip:${wire.channel}"
    private var ws: WebSocket? = null
    private var heard = 0L
    private var delay = 1000L

    fun connect() {
        main.removeCallbacksAndMessages(null)
        ws?.cancel()
        heard = SystemClock.elapsedRealtime()
        onStatus("Connecting…")
        val url = "${wire.url}/realtime/v1/websocket?apikey=${wire.apiKey}&vsn=1.0.0"
        ws = Net.http.newWebSocket(Request.Builder().url(url).build(), Listener())
    }

    /** Sleep freezes timers and drops sockets, so check when the screen turns on. */
    fun ensureFresh() { if (SystemClock.elapsedRealtime() - heard > 25_000) connect() }

    fun close() {
        main.removeCallbacksAndMessages(null)
        ws?.cancel()
        ws = null
    }

    private fun send(event: String, topic: String, payload: JSONObject, ref: String) {
        ws?.send(JSONObject().put("topic", topic).put("event", event).put("payload", payload)
            .put("ref", ref).put("join_ref", "1").toString())
    }

    private val beat = object : Runnable {
        override fun run() {
            if (SystemClock.elapsedRealtime() - heard > 50_000) return connect()
            send("heartbeat", "phoenix", JSONObject(), "hb")
            main.postDelayed(this, 20_000)
        }
    }

    private fun retry(why: String) {
        onStatus("Offline, retrying ($why)")
        main.removeCallbacksAndMessages(null)
        main.postDelayed(::connect, delay)
        delay = minOf(delay * 2, 60_000)
    }

    private inner class Listener : WebSocketListener() {
        /** Ignores callbacks from a socket we've already replaced. */
        private fun ifCurrent(s: WebSocket, f: () -> Unit) { main.post { if (s === ws) f() } }

        override fun onOpen(webSocket: WebSocket, response: Response) = ifCurrent(webSocket) {
            val config = JSONObject().put("broadcast", JSONObject().put("self", false)).put("private", false)
            send("phx_join", topic, JSONObject().put("config", config), "1")
            main.postDelayed(beat, 20_000)
        }

        override fun onMessage(webSocket: WebSocket, text: String) = ifCurrent(webSocket) {
            heard = SystemClock.elapsedRealtime()
            val m = JSONObject(text)
            val payload = m.optJSONObject("payload")
            when (m.optString("event")) {
                "phx_reply" -> if (m.optString("ref") == "1") {
                    if (payload?.optString("status") == "ok") {
                        delay = 1000
                        onStatus("Connected")
                        onJoined()
                    } else retry("channel refused")
                }
                "broadcast" -> payload?.optJSONObject("payload")?.optString("p")?.let(onPayload)
                "phx_error", "phx_close" -> retry("channel closed")
            }
        }

        override fun onClosing(webSocket: WebSocket, code: Int, reason: String) =
            ifCurrent(webSocket) { retry("closed by server") }

        override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) =
            ifCurrent(webSocket) { retry(response?.let { "HTTP ${it.code}" } ?: "no connection") }
    }
}
