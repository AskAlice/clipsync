package dev.clipsync

import org.junit.Assert.*
import org.junit.Test
import java.io.File
import java.util.Base64

class WireTest {
    private val secret = Base64.getUrlEncoder().withoutPadding().encodeToString(ByteArray(32) { 7 })
    private fun pair(json: String) = Wire.PREFIX + Base64.getUrlEncoder().withoutPadding().encodeToString(json.toByteArray())
    private val wire = Wire(pair("""{"url":"https://x","key":"k","secret":"$secret"}"""))
    private val msg = Msg("fixture", 1, "clip", "héllo 👋\n\"q\"/")
    private val data = File("../../testdata")

    @Test fun `opens a message sealed by the desktop app`() {
        assertEquals(data.resolve("channel.txt").readText().trim(), wire.channel)
        assertEquals(msg, wire.open(data.resolve("from_rust.txt").readText().trim()))
    }

    @Test fun `round trips and rejects tampering`() {
        val sealed = wire.seal(msg)
        // CLIPSYNC_WRITE_FIXTURE=1 ./gradlew test  rewrites the fixture the Rust tests read.
        if (System.getenv("CLIPSYNC_WRITE_FIXTURE") != null) data.resolve("from_kotlin.txt").writeText(sealed)
        assertEquals(msg, wire.open(sealed))
        assertNotEquals(sealed, wire.seal(msg))
        val raw = Base64.getDecoder().decode(sealed).also { it[20] = (it[20] + 1).toByte() }
        assertThrows(Exception::class.java) { wire.open(Base64.getEncoder().encodeToString(raw)) }
    }

    @Test fun `rejects bad pairing strings`() {
        for (bad in listOf("", "hello", Wire.PREFIX, pair("""{"url":"ftp://x","key":"k","secret":"$secret"}"""),
            pair("""{"url":"https://x","key":"k","secret":"AAAA"}""")))
            assertThrows(bad, Exception::class.java) { Wire(bad) }
    }

    @Test fun `inbox drops own, repeated and stale messages`() {
        val now = 1_000_000_000L
        val i = Inbox("me")
        fun m(from: String, ts: Long) = Msg(from, ts, "clip", "")
        assertFalse(i.accept(m("me", now), now))
        assertTrue(i.accept(m("a", now), now))
        assertFalse(i.accept(m("a", now), now))
        assertFalse(i.accept(m("a", now - 1), now))
        assertTrue(i.accept(m("b", now - 1), now))
        assertFalse(i.accept(m("c", now - 600_001), now))
    }
}
