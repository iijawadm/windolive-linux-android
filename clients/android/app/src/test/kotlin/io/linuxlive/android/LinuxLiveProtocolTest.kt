package io.linuxlive.android

import io.linuxlive.android.protocol.AxNodeRaw
import io.linuxlive.android.protocol.AxTreeFilter
import io.linuxlive.android.protocol.BrainUrlValidator
import io.linuxlive.android.protocol.CommandParser
import io.linuxlive.android.protocol.MediaCodec
import io.linuxlive.android.protocol.MediaKind
import io.linuxlive.android.protocol.ParsedCommand
import io.linuxlive.android.protocol.SessionMode
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class LinuxLiveProtocolTest {

    @Test
    fun mediaHeaderMatchesRustLayout() {
        val payload = "jpeg".toByteArray(Charsets.US_ASCII)
        val encoded = MediaCodec.encode(MediaKind.SCREEN_FRAME, 0.5, 17, payload)
        // Exact match with clients/core/src/media.rs: struct.pack(">BdI", 1, 0.5, 17)
        val expectedHeader = byteArrayOf(1, 0x3f, 0xe0.toByte(), 0, 0, 0, 0, 0, 0, 0, 0, 0, 17)
        assertArrayEquals(expectedHeader, encoded.copyOfRange(0, 13))
        assertArrayEquals(payload, encoded.copyOfRange(13, encoded.size))
    }

    @Test
    fun commandParserHandlesTouchNavAndElementLines() {
        assertEquals(ParsedCommand.Click(320f, 640f), CommandParser.parse("click 320 640"))
        assertEquals(ParsedCommand.DoubleClick(100f, 200f), CommandParser.parse("double 100 200"))
        assertEquals(ParsedCommand.Drag(10f, 20f, 300f, 400f), CommandParser.parse("drag 10 20 300 400"))
        assertEquals(ParsedCommand.Scroll(500f, 900f, 0f, 350f), CommandParser.parse("scroll 500 900 0 350"))
        assertEquals(ParsedCommand.TypeText("مرحبا"), CommandParser.parse("""type "مرحبا""""))
        assertEquals(ParsedCommand.TypeElement(4, "hello"), CommandParser.parse("""type #4 "hello""""))
        assertEquals(ParsedCommand.PressElement(7), CommandParser.parse("press #7"))
        assertEquals(ParsedCommand.PressKey("back"), CommandParser.parse("press back"))
        assertEquals(ParsedCommand.Open("https://example.com"), CommandParser.parse("""open "https://example.com""""))
        assertEquals(ParsedCommand.Wait(500L), CommandParser.parse("wait 500"))
        assertEquals(ParsedCommand.Say("All set"), CommandParser.parse("""say "All set""""))
        assertEquals(ParsedCommand.Done("Finished"), CommandParser.parse("""done "Finished""""))
    }

    @Test
    fun axFilterStripsPasswordNodesAndSerializesSchema() {
        val raw = listOf(
            AxNodeRaw(0, null, "android.widget.FrameLayout", "Login", null, "root", true, false, 0, 0, 1080, 2400),
            AxNodeRaw(1, 0, "android.widget.EditText", "secret", null, "pwd", true, true, 50, 200, 900, 120),
            AxNodeRaw(2, 1, "android.widget.TextView", "hunter2", null, "pwd_child", true, false, 60, 210, 400, 80),
            AxNodeRaw(3, 0, "android.widget.Button", "Sign In", null, "btn_login", true, false, 50, 400, 900, 120),
        )
        val filtered = AxTreeFilter.filterNodes(raw)
        val titles = filtered.mapNotNull { it.title }
        assertEquals(listOf("Login", "Sign In"), titles)
        val json = filtered.last().toJson()
        // Matches src/windolive/elements.py:parse_table (`n` Int, `id` String)
        assertEquals(2, json.getInt("n"))
        assertEquals("btn_login", json.getString("id"))
        assertEquals("button", json.getString("role"))
        assertFalse(json.has("identifier"))
    }

    @Test
    fun brainUrlValidatorNormalizesCommonInputs() {
        assertEquals("ws://192.168.1.10:8765/v1/session", BrainUrlValidator.normalize("192.168.1.10:8765").getOrThrow())
        assertEquals("ws://10.0.2.2:8765/v1/session", BrainUrlValidator.normalize("http://10.0.2.2:8765").getOrThrow())
        assertEquals("wss://example.com/v1/session", BrainUrlValidator.normalize("https://example.com").getOrThrow())
        assertTrue(BrainUrlValidator.normalize("   ").isFailure)
    }

    @Test
    fun dryRunAndGuideNeverPostInput() {
        assertTrue(SessionMode.DRY_RUN.postsNothing())
        assertTrue(SessionMode.GUIDE.postsNothing())
        assertFalse(SessionMode.DRIVE.postsNothing())
    }
}
