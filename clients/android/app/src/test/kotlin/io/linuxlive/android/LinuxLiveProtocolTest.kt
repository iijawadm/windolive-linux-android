package io.linuxlive.android

import io.linuxlive.android.client.DirectProvider
import io.linuxlive.android.client.SavedPrefs
import io.linuxlive.android.protocol.AppAliases
import io.linuxlive.android.protocol.AxNodeRaw
import io.linuxlive.android.protocol.AxTreeFilter
import io.linuxlive.android.protocol.BrainUrlValidator
import io.linuxlive.android.protocol.ClauseStreamTracker
import io.linuxlive.android.protocol.CommandParser
import io.linuxlive.android.protocol.FrameScaler
import io.linuxlive.android.protocol.MediaCodec
import io.linuxlive.android.protocol.MediaKind
import io.linuxlive.android.protocol.OpenTarget
import io.linuxlive.android.protocol.ParsedCommand
import io.linuxlive.android.protocol.SessionMode
import io.linuxlive.android.protocol.SseLineAccumulator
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
        assertEquals(ParsedCommand.LongPress(120f, 240f), CommandParser.parse("long_press 120 240"))
        assertEquals(ParsedCommand.LongPressElement(3), CommandParser.parse("long_press #3"))
        assertEquals(ParsedCommand.Drag(10f, 20f, 300f, 400f), CommandParser.parse("drag 10 20 300 400"))
        assertEquals(ParsedCommand.Scroll(500f, 900f, 0f, 350f), CommandParser.parse("scroll 500 900 0 350"))
        assertEquals(ParsedCommand.TypeText("مرحبا"), CommandParser.parse("""type "مرحبا""""))
        assertEquals(ParsedCommand.TypeElement(4, "hello"), CommandParser.parse("""type #4 "hello""""))
        assertEquals(ParsedCommand.PressElement(7), CommandParser.parse("press #7"))
        assertEquals(ParsedCommand.PressKey("back"), CommandParser.parse("press back"))
        assertEquals(ParsedCommand.PressKey("enter"), CommandParser.parse("press ENTER"))
        assertEquals(ParsedCommand.Open("https://example.com"), CommandParser.parse("""open "https://example.com""""))
        assertEquals(ParsedCommand.Open("YouTube"), CommandParser.parse("open YouTube"))
        assertEquals(ParsedCommand.Wait(500L), CommandParser.parse("wait 500"))
        assertEquals(ParsedCommand.Say("All set"), CommandParser.parse("""say "All set""""))
        assertEquals(ParsedCommand.Done("Finished"), CommandParser.parse("""done "Finished""""))
    }

    @Test
    fun commandParserStripsMarkdownBulletsAndCodeFences() {
        val raw = """
            ```
            - `open "youtube:linux"`
            1. press #4
            * `type #4 "cats"`
            2) press enter
            ```
            done "Opened YouTube search"
        """.trimIndent()
        val parsed = CommandParser.parseBatch(raw)
        assertEquals(
            listOf(
                ParsedCommand.Open("youtube:linux"),
                ParsedCommand.PressElement(4),
                ParsedCommand.TypeElement(4, "cats"),
                ParsedCommand.PressKey("enter"),
                ParsedCommand.Done("Opened YouTube search"),
            ),
            parsed,
        )
        assertTrue(parsed[0].isDeviceAction())
        assertTrue(parsed[3].isDeviceAction())
        assertFalse(parsed[4].isDeviceAction())
    }

    @Test
    fun appAliasesResolveYoutubeSearchAndArabicApps() {
        assertEquals(OpenTarget.YoutubeSearch("linux tutorial"), AppAliases.resolve("youtube:linux tutorial"))
        assertEquals(OpenTarget.YoutubeSearch("cats"), AppAliases.resolve("youtube search cats"))
        assertEquals(OpenTarget.YoutubeSearch("قطط"), AppAliases.resolve("يوتيوب بحث قطط"))
        assertEquals(
            "https://www.youtube.com/results?search_query=linux+tutorial",
            AppAliases.youtubeSearchUrl("linux tutorial"),
        )
        assertEquals(OpenTarget.App("يوتيوب", "com.google.android.youtube"), AppAliases.resolve("يوتيوب"))
        assertEquals(OpenTarget.App("الإعدادات", "android.settings.SETTINGS"), AppAliases.resolve("الإعدادات"))
        assertEquals(OpenTarget.Url("https://www.example.com"), AppAliases.resolve("www.example.com"))
    }

    @Test
    fun frameScalerUnscalesFrameCoordsToPhysicalPixels() {
        val (sx, sy) = FrameScaler.toScreen(303f, 640f, frameWidth = 606, frameHeight = 1280, screenWidth = 1440, screenHeight = 3040)
        assertEquals(720f, sx, 0.5f)
        assertEquals(1520f, sy, 0.5f)
        val (cx, cy) = FrameScaler.toScreen(9999f, -50f, frameWidth = 606, frameHeight = 1280, screenWidth = 1440, screenHeight = 3040)
        assertEquals(1439f, cx, 0.5f)
        assertEquals(0f, cy, 0.5f)
    }

    @Test
    fun axFilterStripsPasswordNodesAndSerializesSchema() {
        val raw = listOf(
            AxNodeRaw(0, null, "android.widget.FrameLayout", "Login", null, "root", true, false, 0, 0, 1080, 2400),
            AxNodeRaw(1, 0, "android.widget.EditText", "secret", null, "pwd", true, true, 50, 200, 900, 120),
            AxNodeRaw(2, 1, "android.widget.TextView", "hunter2", null, "pwd_child", true, false, 60, 210, 400, 80),
            AxNodeRaw(3, 0, "android.widget.Button", "Sign In", null, "btn_login", true, false, 50, 400, 900, 120, clickable = true),
        )
        val filtered = AxTreeFilter.filterNodes(raw)
        val titles = filtered.mapNotNull { it.title }
        assertEquals(listOf("Login", "Sign In"), titles)
        val json = filtered.last().toJson()
        // Matches src/windolive/elements.py:parse_table (`n` Int, `id` String)
        assertEquals(2, json.getInt("n"))
        assertEquals("btn_login", json.getString("id"))
        assertEquals("button", json.getString("role"))
        assertEquals(3, filtered.last().rawIndex)
        assertTrue(filtered.last().toPromptLine().contains("[tap]"))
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
        assertFalse(SavedPrefs().allowAllRisks)
    }

    @Test
    fun clauseStreamTrackerEmitsEachClauseImmediately() {
        val tracker = ClauseStreamTracker()
        assertEquals(listOf("مكونات البرجر"), tracker.onPartial("مكونات البرجر، خب"))
        assertEquals(listOf("خبز", "برجر"), tracker.onPartial("مكونات البرجر، خبز، برجر، خ"))
        assertEquals(listOf("خس"), tracker.onFinal("مكونات البرجر، خبز، برجر، خس"))
        assertEquals(emptyList<String>(), tracker.onPartial(""))
        assertEquals(listOf("Open YouTube"), tracker.onPartial("Open YouTube. Search"))
        assertEquals(listOf("Search cats"), tracker.onFinal("Open YouTube. Search cats"))
    }

    @Test
    fun sseLineAccumulatorEmitsCompleteLinesAsChunksArrive() {
        val acc = SseLineAccumulator()
        assertEquals(emptyList<String>(), acc.pushChunk("open \"you"))
        assertEquals(listOf("open \"youtube:cats\""), acc.pushChunk("tube:cats\"\nsay \"Hi"))
        assertEquals(listOf("say \"Hi"), acc.flush())
    }

    @Test
    fun providerPresetsUseCurrentModelsAndMigrateRetiredOnes() {
        assertFalse(DirectProvider.GEMINI.presetModels.any { it.startsWith("gemini-2.5") })
        assertFalse(DirectProvider.OPENAI.presetModels.any { it.startsWith("gpt-4o") })
        assertFalse(DirectProvider.ANTHROPIC.presetModels.any { it.contains("4-5") })
        assertEquals("gemini-3.8-flash", DirectProvider.migrateModel(DirectProvider.GEMINI, "gemini-2.5-flash"))
        assertEquals("gemini-3.8-flash", DirectProvider.migrateModel(DirectProvider.GEMINI, "gemini-2.5-pro"))
        assertEquals("gpt-6-luna", DirectProvider.migrateModel(DirectProvider.OPENAI, "gpt-4o-mini"))
        assertEquals("claude-sonnet-5-6", DirectProvider.migrateModel(DirectProvider.ANTHROPIC, "claude-sonnet-4-5"))
        // Custom model names are always preserved verbatim.
        assertEquals("my-custom-model-v9", DirectProvider.migrateModel(DirectProvider.GEMINI, "my-custom-model-v9"))
    }
}
