package io.windolive.android

import android.Manifest
import android.content.Intent
import android.os.Bundle
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Mic
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Security
import androidx.compose.material.icons.rounded.Send
import androidx.compose.material.icons.rounded.Stop
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.windolive.android.accessibility.WindoliveAccessibilityService
import io.windolive.android.client.LogEntry
import io.windolive.android.client.PendingConfirm
import io.windolive.android.client.WindoliveSessionClient
import io.windolive.android.protocol.SessionMode
import io.windolive.android.ui.theme.ConfirmAmber
import io.windolive.android.ui.theme.DangerRed
import io.windolive.android.ui.theme.GlassBorder
import io.windolive.android.ui.theme.GlassCard
import io.windolive.android.ui.theme.ObsidianBg
import io.windolive.android.ui.theme.ReadyEmerald
import io.windolive.android.ui.theme.SpecularCyan
import io.windolive.android.ui.theme.TextPrimary
import io.windolive.android.ui.theme.TextSecondary
import io.windolive.android.ui.theme.WindoliveTheme
import io.windolive.android.voice.VoiceController

class MainActivity : ComponentActivity() {

    private lateinit var voice: VoiceController
    private lateinit var client: WindoliveSessionClient

    private val micPermission = registerForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { granted ->
        if (granted) startVoice()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val dm = resources.displayMetrics
        voice = VoiceController(applicationContext)
        client = WindoliveSessionClient(
            displayWidth = dm.widthPixels,
            displayHeight = dm.heightPixels,
            onSpeak = { voice.speak(it) },
        )
        WindoliveAccessibilityService.instance?.onEmergencyStop = {
            client.emergencyStop("Volume-Down×2 emergency stop")
        }

        setContent {
            WindoliveTheme {
                val ui by client.state.collectAsState()
                val axReady by WindoliveAccessibilityService.connectedFlow.collectAsState()
                WindoliveHomeScreen(
                    statusText = ui.statusText,
                    connected = ui.connected,
                    connecting = ui.connecting,
                    axReady = axReady,
                    brainUrl = ui.brainUrl,
                    mode = ui.mode,
                    speakReplies = ui.speakReplies,
                    pendingConfirm = ui.pendingConfirm,
                    timeline = ui.timeline,
                    onBrainUrlChange = client::setBrainUrl,
                    onConnectToggle = {
                        if (ui.connected || ui.connecting) client.disconnect() else client.connect(ui.brainUrl)
                    },
                    onOpenAccessibility = {
                        startActivity(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS))
                    },
                    onModeChange = client::setMode,
                    onSpeakToggle = client::setSpeakReplies,
                    onSend = client::sendTask,
                    onMic = { micPermission.launch(Manifest.permission.RECORD_AUDIO) },
                    onStop = {
                        voice.stopSpeaking()
                        client.emergencyStop()
                    },
                    onConfirm = { cid, allow -> client.replyConfirm(cid, allow) },
                )
            }
        }
    }

    private fun startVoice() {
        voice.startListening(
            onResult = { client.sendTask(it) },
            onError = { /* reported through recognizer state */ },
        )
    }

    override fun onDestroy() {
        client.disconnect()
        voice.release()
        super.onDestroy()
    }
}

@Composable
private fun WindoliveHomeScreen(
    statusText: String,
    connected: Boolean,
    connecting: Boolean,
    axReady: Boolean,
    brainUrl: String,
    mode: SessionMode,
    speakReplies: Boolean,
    pendingConfirm: PendingConfirm?,
    timeline: List<LogEntry>,
    onBrainUrlChange: (String) -> Unit,
    onConnectToggle: () -> Unit,
    onOpenAccessibility: () -> Unit,
    onModeChange: (SessionMode) -> Unit,
    onSpeakToggle: (Boolean) -> Unit,
    onSend: (String) -> Unit,
    onMic: () -> Unit,
    onStop: () -> Unit,
    onConfirm: (String, Boolean) -> Unit,
) {
    var inputText by remember { mutableStateOf("") }
    val dotColor = when {
        pendingConfirm != null -> ConfirmAmber
        connected -> ReadyEmerald
        connecting -> SpecularCyan
        else -> TextSecondary
    }

    Surface(modifier = Modifier.fillMaxSize(), color = ObsidianBg) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(horizontal = 16.dp, vertical = 20.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            // Header
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Box(
                        modifier = Modifier
                            .size(11.dp)
                            .clip(CircleShape)
                            .background(dotColor),
                    )
                    Spacer(Modifier.width(10.dp))
                    Column {
                        Text(
                            text = "WINDOLIVE",
                            color = TextPrimary,
                            fontWeight = FontWeight.ExtraBold,
                            fontSize = 18.sp,
                            letterSpacing = 1.sp,
                        )
                        Text(
                            text = statusText,
                            color = TextSecondary,
                            fontSize = 12.sp,
                            maxLines = 1,
                        )
                    }
                }
                Button(
                    onClick = onConnectToggle,
                    colors = ButtonDefaults.buttonColors(
                        containerColor = if (connected) DangerRed.copy(alpha = 0.25f) else SpecularCyan,
                        contentColor = if (connected) Color(0xFFFECACA) else Color(0xFF06131F),
                    ),
                    shape = RoundedCornerShape(999.dp),
                ) {
                    Icon(
                        imageVector = if (connected) Icons.Rounded.Stop else Icons.Rounded.PlayArrow,
                        contentDescription = null,
                        modifier = Modifier.size(18.dp),
                    )
                    Spacer(Modifier.width(4.dp))
                    Text(if (connected) "Disconnect" else "Connect", fontSize = 12.sp, fontWeight = FontWeight.Bold)
                }
            }

            // Connection & Accessibility Card
            Card(
                colors = CardDefaults.cardColors(containerColor = GlassCard),
                border = BorderStroke(1.dp, GlassBorder),
                shape = RoundedCornerShape(20.dp),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    OutlinedTextField(
                        value = brainUrl,
                        onValueChange = onBrainUrlChange,
                        label = { Text("Brain WebSocket URL (adb reverse :8765)", fontSize = 12.sp) },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                        colors = OutlinedTextFieldDefaults.colors(
                            focusedBorderColor = SpecularCyan,
                            unfocusedBorderColor = GlassBorder,
                            focusedTextColor = TextPrimary,
                            unfocusedTextColor = TextPrimary,
                        ),
                        shape = RoundedCornerShape(14.dp),
                    )

                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        SessionMode.entries.forEach { m ->
                            val selected = mode == m
                            FilterChip(
                                selected = selected,
                                onClick = { onModeChange(m) },
                                label = {
                                    Text(
                                        when (m) {
                                            SessionMode.DRY_RUN -> "Dry Run"
                                            SessionMode.GUIDE -> "Guide"
                                            SessionMode.DRIVE -> "Drive"
                                        },
                                        fontSize = 12.sp,
                                    )
                                },
                                colors = FilterChipDefaults.filterChipColors(
                                    selectedContainerColor = if (m == SessionMode.DRIVE) {
                                        DangerRed.copy(alpha = 0.25f)
                                    } else {
                                        SpecularCyan.copy(alpha = 0.22f)
                                    },
                                    selectedLabelColor = TextPrimary,
                                ),
                            )
                        }
                    }

                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = if (axReady) "Accessibility: Active (Vol-Down×2 stops)" else "Accessibility: Disabled",
                            color = if (axReady) ReadyEmerald else ConfirmAmber,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.Medium,
                        )
                        if (!axReady) {
                            Button(
                                onClick = onOpenAccessibility,
                                colors = ButtonDefaults.buttonColors(containerColor = ConfirmAmber.copy(alpha = 0.2f), contentColor = ConfirmAmber),
                                shape = RoundedCornerShape(999.dp),
                            ) {
                                Text("Enable", fontSize = 11.sp)
                            }
                        }
                    }

                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text("Speak replies out loud (TTS)", color = TextSecondary, fontSize = 12.sp)
                        Switch(checked = speakReplies, onCheckedChange = onSpeakToggle)
                    }
                }
            }

            // Inline Risky Action Confirm Banner
            if (pendingConfirm != null) {
                Card(
                    colors = CardDefaults.cardColors(containerColor = Color(0xFF2D1C0C)),
                    border = BorderStroke(1.dp, ConfirmAmber),
                    shape = RoundedCornerShape(18.dp),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Column(modifier = Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Icon(Icons.Rounded.Security, contentDescription = null, tint = ConfirmAmber, modifier = Modifier.size(18.dp))
                            Spacer(Modifier.width(6.dp))
                            Text("Safety Gate — Confirmation Required", color = ConfirmAmber, fontWeight = FontWeight.Bold, fontSize = 13.sp)
                        }
                        Text(pendingConfirm.question, color = TextPrimary, fontSize = 13.sp)
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Button(
                                onClick = { onConfirm(pendingConfirm.confirmId, true) },
                                colors = ButtonDefaults.buttonColors(containerColor = ReadyEmerald.copy(alpha = 0.25f), contentColor = ReadyEmerald),
                            ) {
                                Icon(Icons.Rounded.Check, contentDescription = null, modifier = Modifier.size(16.dp))
                                Spacer(Modifier.width(4.dp))
                                Text("Allow Once")
                            }
                            Button(
                                onClick = { onConfirm(pendingConfirm.confirmId, false) },
                                colors = ButtonDefaults.buttonColors(containerColor = DangerRed.copy(alpha = 0.25f), contentColor = Color(0xFFFECACA)),
                            ) {
                                Icon(Icons.Rounded.Close, contentDescription = null, modifier = Modifier.size(16.dp))
                                Spacer(Modifier.width(4.dp))
                                Text("Deny")
                            }
                        }
                    }
                }
            }

            // Live Step Timeline
            Card(
                colors = CardDefaults.cardColors(containerColor = Color(0xFF0E1523)),
                border = BorderStroke(1.dp, GlassBorder.copy(alpha = 0.6f)),
                shape = RoundedCornerShape(18.dp),
                modifier = Modifier
                    .weight(1f)
                    .fillMaxWidth(),
            ) {
                if (timeline.isEmpty()) {
                    Box(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                        Text(
                            "Connect & ask WINDOLIVE in Arabic or English.\nDry Run plans safely without touching apps.",
                            color = TextSecondary,
                            fontSize = 12.sp,
                        )
                    }
                } else {
                    LazyColumn(
                        modifier = Modifier
                            .fillMaxSize()
                            .padding(12.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        items(timeline) { entry ->
                            Text(
                                text = "[${entry.time}] ${entry.tag}: ${entry.message}",
                                color = when (entry.tag) {
                                    "ERROR", "STOP" -> Color(0xFFFCA5A5)
                                    "SAFETY" -> ConfirmAmber
                                    "WINDOLIVE", "READY" -> ReadyEmerald
                                    "YOU" -> SpecularCyan
                                    else -> MaterialTheme.colorScheme.onSurface
                                },
                                fontSize = 12.sp,
                                fontFamily = FontFamily.Monospace,
                            )
                        }
                    }
                }
            }

            // Bottom Command + Voice + Stop Bar
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                OutlinedTextField(
                    value = inputText,
                    onValueChange = { inputText = it },
                    placeholder = { Text("Ask WINDOLIVE… (AR / EN)", fontSize = 13.sp) },
                    singleLine = true,
                    modifier = Modifier.weight(1f),
                    colors = OutlinedTextFieldDefaults.colors(
                        focusedBorderColor = SpecularCyan,
                        unfocusedBorderColor = GlassBorder,
                        focusedTextColor = TextPrimary,
                        unfocusedTextColor = TextPrimary,
                    ),
                    shape = RoundedCornerShape(16.dp),
                )
                IconButton(
                    onClick = {
                        if (inputText.isNotBlank()) {
                            onSend(inputText)
                            inputText = ""
                        }
                    },
                    modifier = Modifier
                        .size(46.dp)
                        .clip(CircleShape)
                        .background(SpecularCyan.copy(alpha = 0.22f)),
                ) {
                    Icon(Icons.Rounded.Send, contentDescription = "Send", tint = SpecularCyan)
                }
                IconButton(
                    onClick = onMic,
                    modifier = Modifier
                        .size(46.dp)
                        .clip(CircleShape)
                        .background(GlassCard),
                ) {
                    Icon(Icons.Rounded.Mic, contentDescription = "Talk", tint = TextPrimary)
                }
                IconButton(
                    onClick = onStop,
                    modifier = Modifier
                        .size(46.dp)
                        .clip(CircleShape)
                        .background(DangerRed.copy(alpha = 0.25f)),
                ) {
                    Icon(Icons.Rounded.Stop, contentDescription = "Stop", tint = Color(0xFFFECACA))
                }
            }
            Spacer(Modifier.height(4.dp))
        }
    }
}
