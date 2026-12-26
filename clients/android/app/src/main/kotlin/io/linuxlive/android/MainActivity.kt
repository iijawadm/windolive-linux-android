package io.linuxlive.android

import android.Manifest
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Send
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.Home
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material.icons.rounded.Warning
import androidx.compose.material3.AssistChip
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CenterAlignedTopAppBar
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ElevatedCard
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.linuxlive.android.client.BackendType
import io.linuxlive.android.client.DirectProvider
import io.linuxlive.android.client.LinuxLiveUiState
import io.linuxlive.android.client.LogEntry
import io.linuxlive.android.client.PendingConfirm
import io.linuxlive.android.client.ThemeMode
import io.linuxlive.android.protocol.SessionMode
import io.linuxlive.android.ui.theme.ConfirmAmber
import io.linuxlive.android.ui.theme.ConfirmContainerDark
import io.linuxlive.android.ui.theme.ConfirmContainerLight
import io.linuxlive.android.ui.theme.LinuxLiveTheme
import io.linuxlive.android.ui.theme.ReadyGreen

class MainActivity : ComponentActivity() {

    private val viewModel: LinuxLiveViewModel by viewModels()

    private val micPermission = registerForActivityResult(
        ActivityResultContracts.RequestPermission(),
    ) { granted ->
        if (granted) viewModel.startVoice()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)

        setContent {
            val ui by viewModel.state.collectAsState()
            val axReady by viewModel.axReady.collectAsState()

            LinuxLiveTheme(themeMode = ui.themeMode, dynamicColor = ui.dynamicColor) {
                LinuxLiveRoot(
                    ui = ui,
                    axReady = axReady,
                    onModeChange = viewModel::setMode,
                    onBrainUrlChange = viewModel::setBrainUrl,
                    onConnectToggle = viewModel::toggleConnect,
                    onConnectWith = viewModel::connectWith,
                    onTestConnection = viewModel::testConnection,
                    onBackendChange = viewModel::setBackendType,
                    onDirectProviderChange = viewModel::setDirectProvider,
                    onDirectConfigSave = viewModel::setDirectConfig,
                    onThemeChange = viewModel::setThemeMode,
                    onDynamicColorChange = viewModel::setDynamicColor,
                    onSpeakToggle = viewModel::setSpeakReplies,
                    onAllowAllRisksChange = viewModel::setAllowAllRisks,
                    onOpenAccessibility = {
                        runCatching { startActivity(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS)) }
                    },
                    onOpenAppInfo = {
                        runCatching {
                            startActivity(
                                Intent(
                                    Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                                    Uri.fromParts("package", packageName, null),
                                ),
                            )
                        }
                    },
                    onSend = viewModel::send,
                    onMic = { micPermission.launch(Manifest.permission.RECORD_AUDIO) },
                    onStop = viewModel::stop,
                    onConfirm = viewModel::replyConfirm,
                    onAllowAllFromPrompt = viewModel::allowAllFromPrompt,
                    onClearTimeline = viewModel::clearTimeline,
                )
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
private fun LinuxLiveRoot(
    ui: LinuxLiveUiState,
    axReady: Boolean,
    onModeChange: (SessionMode) -> Unit,
    onBrainUrlChange: (String) -> Unit,
    onConnectToggle: () -> Unit,
    onConnectWith: (String) -> Unit,
    onTestConnection: () -> Unit,
    onBackendChange: (BackendType) -> Unit,
    onDirectProviderChange: (DirectProvider) -> Unit,
    onDirectConfigSave: (String, String, String) -> Unit,
    onThemeChange: (ThemeMode) -> Unit,
    onDynamicColorChange: (Boolean) -> Unit,
    onSpeakToggle: (Boolean) -> Unit,
    onAllowAllRisksChange: (Boolean) -> Unit,
    onOpenAccessibility: () -> Unit,
    onOpenAppInfo: () -> Unit,
    onSend: (String) -> Unit,
    onMic: () -> Unit,
    onStop: () -> Unit,
    onConfirm: (String, Boolean) -> Unit,
    onAllowAllFromPrompt: (String) -> Unit,
    onClearTimeline: () -> Unit,
) {
    var selectedTab by rememberSaveable { mutableIntStateOf(0) }
    val imeVisible = WindowInsets.isImeVisible

    val statusDotColor = when {
        ui.pendingConfirm != null -> ConfirmAmber
        ui.backendType == BackendType.DIRECT_AI -> ReadyGreen
        ui.connected -> ReadyGreen
        ui.connecting -> MaterialTheme.colorScheme.secondary
        else -> MaterialTheme.colorScheme.outline
    }

    Scaffold(
        modifier = Modifier.fillMaxSize(),
        containerColor = MaterialTheme.colorScheme.surface,
        contentWindowInsets = WindowInsets.navigationBars,
        topBar = {
            CenterAlignedTopAppBar(
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = MaterialTheme.colorScheme.surfaceContainer,
                ),
                navigationIcon = {
                    Row(
                        modifier = Modifier.padding(start = 16.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Box(
                            modifier = Modifier
                                .size(9.dp)
                                .clip(CircleShape)
                                .background(statusDotColor),
                        )
                        Text(
                            text = when {
                                ui.backendType == BackendType.DIRECT_AI -> "Direct"
                                ui.connected -> "Live"
                                ui.connecting -> "…"
                                else -> "Offline"
                            },
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                },
                title = {
                    Text(
                        text = "LinuxLive",
                        style = MaterialTheme.typography.titleLarge,
                        fontWeight = FontWeight.SemiBold,
                    )
                },
                actions = {
                    if (ui.backendType == BackendType.BRAIN_WS) {
                        FilledTonalButton(
                            onClick = onConnectToggle,
                            modifier = Modifier.padding(end = 12.dp),
                            contentPadding = PaddingValues(horizontal = 12.dp, vertical = 0.dp),
                        ) {
                            if (ui.connected || ui.connecting) {
                                Icon(
                                    painter = painterResource(R.drawable.ic_stop),
                                    contentDescription = null,
                                    modifier = Modifier.size(16.dp),
                                )
                            } else {
                                Icon(
                                    imageVector = Icons.Rounded.PlayArrow,
                                    contentDescription = null,
                                    modifier = Modifier.size(16.dp),
                                )
                            }
                            Spacer(Modifier.width(4.dp))
                            Text(
                                text = when {
                                    ui.connected -> "Disconnect"
                                    ui.connecting -> "Cancel"
                                    else -> "Connect"
                                },
                                style = MaterialTheme.typography.labelLarge,
                            )
                        }
                    }
                },
            )
        },
        bottomBar = {
            if (!imeVisible) {
                NavigationBar(containerColor = MaterialTheme.colorScheme.surfaceContainer) {
                    NavigationBarItem(
                        selected = selectedTab == 0,
                        onClick = { selectedTab = 0 },
                        icon = { Icon(Icons.Rounded.Home, contentDescription = "Live") },
                        label = { Text("Live") },
                    )
                    NavigationBarItem(
                        selected = selectedTab == 1,
                        onClick = { selectedTab = 1 },
                        icon = { Icon(painter = painterResource(R.drawable.ic_link), contentDescription = "Connect") },
                        label = { Text("Connect") },
                    )
                    NavigationBarItem(
                        selected = selectedTab == 2,
                        onClick = { selectedTab = 2 },
                        icon = { Icon(Icons.Rounded.Settings, contentDescription = "Settings") },
                        label = { Text("Settings") },
                    )
                }
            }
        },
    ) { innerPadding ->
        Box(
            modifier = Modifier
                .fillMaxSize()
                .padding(innerPadding)
                .consumeWindowInsets(innerPadding)
                .imePadding(),
        ) {
            when (selectedTab) {
                0 -> LiveTab(
                    ui = ui,
                    axReady = axReady,
                    onModeChange = onModeChange,
                    onOpenAccessibility = onOpenAccessibility,
                    onOpenAppInfo = onOpenAppInfo,
                    onGoConnect = { selectedTab = 1 },
                    onSend = onSend,
                    onMic = onMic,
                    onStop = onStop,
                    onConfirm = onConfirm,
                    onAllowAllFromPrompt = onAllowAllFromPrompt,
                    onClear = onClearTimeline,
                )

                1 -> ConnectTab(
                    ui = ui,
                    axReady = axReady,
                    onBackendChange = onBackendChange,
                    onBrainUrlChange = onBrainUrlChange,
                    onConnectToggle = onConnectToggle,
                    onConnectWith = onConnectWith,
                    onTestConnection = onTestConnection,
                    onOpenAccessibility = onOpenAccessibility,
                    onOpenAppInfo = onOpenAppInfo,
                )

                2 -> SettingsTab(
                    ui = ui,
                    onThemeChange = onThemeChange,
                    onDynamicColorChange = onDynamicColorChange,
                    onSpeakToggle = onSpeakToggle,
                    onAllowAllRisksChange = onAllowAllRisksChange,
                    onDirectProviderChange = onDirectProviderChange,
                    onDirectConfigSave = onDirectConfigSave,
                )
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun LiveTab(
    ui: LinuxLiveUiState,
    axReady: Boolean,
    onModeChange: (SessionMode) -> Unit,
    onOpenAccessibility: () -> Unit,
    onOpenAppInfo: () -> Unit,
    onGoConnect: () -> Unit,
    onSend: (String) -> Unit,
    onMic: () -> Unit,
    onStop: () -> Unit,
    onConfirm: (String, Boolean) -> Unit,
    onAllowAllFromPrompt: (String) -> Unit,
    onClear: () -> Unit,
) {
    var inputText by remember { mutableStateOf("") }
    val listState = rememberLazyListState()

    LaunchedEffect(ui.timeline.size) {
        if (ui.timeline.isNotEmpty()) {
            listState.animateScrollToItem(ui.timeline.lastIndex)
        }
    }

    Column(modifier = Modifier.fillMaxSize()) {
        // Segmented Mode Control (Material 3)
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            SingleChoiceSegmentedButtonRow(modifier = Modifier.weight(1f)) {
                SessionMode.entries.forEachIndexed { index, mode ->
                    SegmentedButton(
                        selected = ui.mode == mode,
                        onClick = { onModeChange(mode) },
                        shape = SegmentedButtonDefaults.itemShape(index, SessionMode.entries.size),
                        label = {
                            Text(
                                text = when (mode) {
                                    SessionMode.DRY_RUN -> "Dry Run"
                                    SessionMode.GUIDE -> "Guide"
                                    SessionMode.DRIVE -> "Drive"
                                },
                                maxLines = 1,
                            )
                        },
                    )
                }
            }
            if (ui.timeline.isNotEmpty()) {
                IconButton(onClick = onClear) {
                    Icon(
                        imageVector = Icons.Rounded.Delete,
                        contentDescription = "Clear timeline",
                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }

        // Accessibility warning banner
        if (!axReady) {
            Card(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp, vertical = 4.dp),
                colors = CardDefaults.cardColors(
                    containerColor = MaterialTheme.colorScheme.secondaryContainer,
                ),
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 14.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Icon(
                        painter = painterResource(R.drawable.ic_accessibility),
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.onSecondaryContainer,
                        modifier = Modifier.size(22.dp),
                    )
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = "Accessibility Service is off",
                            style = MaterialTheme.typography.labelLarge,
                            color = MaterialTheme.colorScheme.onSecondaryContainer,
                        )
                        Text(
                            text = "Enable to read screen elements & capture frames.",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSecondaryContainer.copy(alpha = 0.85f),
                        )
                    }
                    FilledTonalButton(
                        onClick = onOpenAccessibility,
                        contentPadding = PaddingValues(horizontal = 12.dp, vertical = 0.dp),
                    ) {
                        Text("Enable", style = MaterialTheme.typography.labelLarge)
                    }
                }
            }
        }

        // Inline hint when Dry Run / Guide prevented executing device actions
        if (ui.dryRunBlockedAction && ui.mode != SessionMode.DRIVE) {
            val isDark = MaterialTheme.colorScheme.surface.red < 0.5f
            Card(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp, vertical = 4.dp),
                colors = CardDefaults.cardColors(
                    containerColor = if (isDark) ConfirmContainerDark else ConfirmContainerLight,
                ),
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 14.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Icon(
                        imageVector = Icons.Rounded.Warning,
                        contentDescription = null,
                        tint = ConfirmAmber,
                        modifier = Modifier.size(20.dp),
                    )
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = "Preview mode only",
                            style = MaterialTheme.typography.labelLarge,
                            color = ConfirmAmber,
                        )
                        Text(
                            text = "Switch to Drive so LinuxLive can open apps, tap, and search.",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurface.copy(alpha = 0.85f),
                        )
                    }
                    Button(
                        onClick = { onModeChange(SessionMode.DRIVE) },
                        contentPadding = PaddingValues(horizontal = 12.dp, vertical = 0.dp),
                    ) {
                        Text("Drive", style = MaterialTheme.typography.labelLarge)
                    }
                }
            }
        }

        // Inline Safety Gate Confirmation Card
        val pending: PendingConfirm? = ui.pendingConfirm
        if (pending != null) {
            val isDark = MaterialTheme.colorScheme.surface.red < 0.5f
            Card(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp, vertical = 6.dp),
                colors = CardDefaults.cardColors(
                    containerColor = if (isDark) ConfirmContainerDark else ConfirmContainerLight,
                ),
            ) {
                Column(
                    modifier = Modifier.padding(14.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        Icon(
                            painter = painterResource(R.drawable.ic_shield),
                            contentDescription = null,
                            tint = ConfirmAmber,
                            modifier = Modifier.size(18.dp),
                        )
                        Text(
                            text = "Safety Gate — Confirmation Required",
                            style = MaterialTheme.typography.titleMedium,
                            color = ConfirmAmber,
                        )
                    }
                    Text(
                        text = pending.question,
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurface,
                    )
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Button(
                            onClick = { onConfirm(pending.confirmId, true) },
                            contentPadding = PaddingValues(horizontal = 10.dp, vertical = 0.dp),
                        ) {
                            Icon(Icons.Rounded.Check, contentDescription = null, modifier = Modifier.size(16.dp))
                            Spacer(Modifier.width(4.dp))
                            Text("Allow Once", maxLines = 1)
                        }
                        FilledTonalButton(
                            onClick = { onAllowAllFromPrompt(pending.confirmId) },
                            contentPadding = PaddingValues(horizontal = 10.dp, vertical = 0.dp),
                        ) {
                            Text("Allow All", maxLines = 1)
                        }
                        OutlinedButton(
                            onClick = { onConfirm(pending.confirmId, false) },
                            contentPadding = PaddingValues(horizontal = 10.dp, vertical = 0.dp),
                            colors = ButtonDefaults.outlinedButtonColors(contentColor = MaterialTheme.colorScheme.error),
                        ) {
                            Icon(Icons.Rounded.Close, contentDescription = null, modifier = Modifier.size(16.dp))
                            Spacer(Modifier.width(4.dp))
                            Text("Deny", maxLines = 1)
                        }
                    }
                }
            }
        }

        // Conversation / Step Timeline
        if (ui.timeline.isEmpty()) {
            Column(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxWidth()
                    .padding(horizontal = 24.dp),
                verticalArrangement = Arrangement.Center,
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Icon(
                    painter = painterResource(R.drawable.ic_shield),
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.primary,
                    modifier = Modifier.size(44.dp),
                )
                Spacer(Modifier.height(12.dp))
                Text(
                    text = if (ui.connected || ui.backendType == BackendType.DIRECT_AI) {
                        "LinuxLive is Ready"
                    } else {
                        "Connect to Start"
                    },
                    style = MaterialTheme.typography.titleLarge,
                    color = MaterialTheme.colorScheme.onSurface,
                )
                Spacer(Modifier.height(6.dp))
                Text(
                    text = if (ui.backendType == BackendType.DIRECT_AI) {
                        "Standalone ARTEMIS Flash Loop (${ui.directModel}). Switch to Drive to open apps, tap, and search directly."
                    } else {
                        "Connect to your Linux brain or switch to Direct AI in Connect. Ask in Arabic or English."
                    },
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Spacer(Modifier.height(16.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (!ui.connected && ui.backendType == BackendType.BRAIN_WS) {
                        Button(onClick = onGoConnect) {
                            Text("Setup Connection")
                        }
                    } else {
                        AssistChip(
                            onClick = { onSend("What is on my screen right now?") },
                            label = { Text("Inspect screen") },
                        )
                        AssistChip(
                            onClick = { onSend("شو ظاهر على شاشتي؟") },
                            label = { Text("وصف الشاشة") },
                        )
                    }
                }
                if (!axReady) {
                    Spacer(Modifier.height(8.dp))
                    TextButton(onClick = onOpenAppInfo) {
                        Text("Android 13+ Restricted Settings help")
                    }
                }
            }
        } else {
            LazyColumn(
                state = listState,
                modifier = Modifier
                    .weight(1f)
                    .fillMaxWidth(),
                contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                items(ui.timeline, key = { it.id }) { entry ->
                    TimelineItemCard(entry)
                }
            }
        }

        // Docked Composer Bar (Material 3)
        Surface(
            color = MaterialTheme.colorScheme.surfaceContainerLow,
            tonalElevation = 2.dp,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column {
                Text(
                    text = if (ui.listening) {
                        "Live mic: ${ui.liveTranscript.ifBlank { "Listening… speak naturally (acts per sentence)" }}"
                    } else {
                        ui.statusText
                    },
                    style = MaterialTheme.typography.labelSmall,
                    color = if (ui.listening) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 8.dp),
                )
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 12.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    OutlinedTextField(
                        value = inputText,
                        onValueChange = { inputText = it },
                        placeholder = {
                            Text(
                                text = "Ask LinuxLive…",
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        },
                        singleLine = false,
                        maxLines = 3,
                        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Send),
                        keyboardActions = KeyboardActions(
                            onSend = {
                                if (inputText.isNotBlank()) {
                                    onSend(inputText)
                                    inputText = ""
                                }
                            },
                        ),
                        shape = RoundedCornerShape(24.dp),
                        modifier = Modifier.weight(1f),
                    )
                    FilledIconButton(
                        onClick = {
                            if (inputText.isNotBlank()) {
                                onSend(inputText)
                                inputText = ""
                            }
                        },
                        modifier = Modifier.size(48.dp),
                    ) {
                        Icon(Icons.AutoMirrored.Rounded.Send, contentDescription = "Send")
                    }
                    FilledTonalIconButton(
                        onClick = onMic,
                        colors = if (ui.listening) {
                            IconButtonDefaults.filledTonalIconButtonColors(
                                containerColor = MaterialTheme.colorScheme.errorContainer,
                                contentColor = MaterialTheme.colorScheme.onErrorContainer,
                            )
                        } else {
                            IconButtonDefaults.filledTonalIconButtonColors()
                        },
                        modifier = Modifier.size(48.dp),
                    ) {
                        Icon(
                            painter = painterResource(if (ui.listening) R.drawable.ic_stop else R.drawable.ic_mic),
                            contentDescription = if (ui.listening) "Stop live voice" else "Start live voice",
                        )
                    }
                    if (ui.busy && !ui.listening) {
                        FilledIconButton(
                            onClick = onStop,
                            colors = IconButtonDefaults.filledIconButtonColors(
                                containerColor = MaterialTheme.colorScheme.errorContainer,
                                contentColor = MaterialTheme.colorScheme.onErrorContainer,
                            ),
                            modifier = Modifier.size(48.dp),
                        ) {
                            Icon(painter = painterResource(R.drawable.ic_stop), contentDescription = "Stop")
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun TimelineItemCard(entry: LogEntry) {
    val isUser = entry.tag == "YOU"
    val isError = entry.tag == "ERROR" || entry.tag == "STOP"
    val isStep = entry.tag == "STEP"
    val container = when {
        isUser -> MaterialTheme.colorScheme.primaryContainer
        isError -> MaterialTheme.colorScheme.errorContainer
        isStep -> MaterialTheme.colorScheme.surfaceContainerLow
        else -> MaterialTheme.colorScheme.surfaceContainerHigh
    }
    val content = when {
        isUser -> MaterialTheme.colorScheme.onPrimaryContainer
        isError -> MaterialTheme.colorScheme.onErrorContainer
        else -> MaterialTheme.colorScheme.onSurface
    }
    val alignment = if (isUser) Alignment.End else Alignment.Start

    Column(modifier = Modifier.fillMaxWidth(), horizontalAlignment = alignment) {
        Surface(
            color = container,
            shape = RoundedCornerShape(18.dp),
            modifier = Modifier.fillMaxWidth(if (isUser) 0.86f else 0.96f),
        ) {
            Column(modifier = Modifier.padding(horizontal = 14.dp, vertical = 10.dp)) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = entry.tag,
                        style = MaterialTheme.typography.labelSmall,
                        fontWeight = FontWeight.Bold,
                        color = if (isError) MaterialTheme.colorScheme.error else content.copy(alpha = 0.78f),
                    )
                    Text(
                        text = entry.time,
                        style = MaterialTheme.typography.labelSmall,
                        color = content.copy(alpha = 0.55f),
                    )
                }
                Spacer(Modifier.height(2.dp))
                Text(
                    text = entry.message,
                    style = if (isStep) {
                        MaterialTheme.typography.bodyMedium.copy(fontFamily = FontFamily.Monospace)
                    } else {
                        MaterialTheme.typography.bodyMedium
                    },
                    color = content,
                )
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ConnectTab(
    ui: LinuxLiveUiState,
    axReady: Boolean,
    onBackendChange: (BackendType) -> Unit,
    onBrainUrlChange: (String) -> Unit,
    onConnectToggle: () -> Unit,
    onConnectWith: (String) -> Unit,
    onTestConnection: () -> Unit,
    onOpenAccessibility: () -> Unit,
    onOpenAppInfo: () -> Unit,
) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        Text("Backend Mode", style = MaterialTheme.typography.titleMedium)
        SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
            BackendType.entries.forEachIndexed { i, b ->
                SegmentedButton(
                    selected = ui.backendType == b,
                    onClick = { onBackendChange(b) },
                    shape = SegmentedButtonDefaults.itemShape(i, BackendType.entries.size),
                    label = { Text(b.label) },
                )
            }
        }

        if (ui.backendType == BackendType.BRAIN_WS) {
            ElevatedCard(modifier = Modifier.fillMaxWidth()) {
                Column(
                    modifier = Modifier.padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Icon(painter = painterResource(R.drawable.ic_devices), contentDescription = null, tint = MaterialTheme.colorScheme.primary)
                        Text("LinuxLive Brain WebSocket", style = MaterialTheme.typography.titleMedium)
                    }
                    OutlinedTextField(
                        value = ui.brainUrl,
                        onValueChange = onBrainUrlChange,
                        label = { Text("Brain URL") },
                        placeholder = { Text("ws://127.0.0.1:8765/v1/session") },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        AssistChip(
                            onClick = { onConnectWith("ws://127.0.0.1:8765/v1/session") },
                            label = { Text("USB") },
                        )
                        AssistChip(
                            onClick = { onConnectWith("ws://10.0.2.2:8765/v1/session") },
                            label = { Text("Emulator") },
                        )
                        AssistChip(
                            onClick = { onBrainUrlChange("ws://192.168.1.") },
                            label = { Text("LAN / Wi-Fi") },
                        )
                    }
                    if (!ui.lastTestResult.isNullOrBlank()) {
                        Text(
                            text = ui.lastTestResult,
                            style = MaterialTheme.typography.labelLarge,
                            color = if (ui.lastTestResult.startsWith("Reachable")) ReadyGreen else MaterialTheme.colorScheme.error,
                        )
                    }
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        OutlinedButton(onClick = onTestConnection) {
                            Icon(painter = painterResource(R.drawable.ic_wifi), contentDescription = null, modifier = Modifier.size(16.dp))
                            Spacer(Modifier.width(6.dp))
                            Text("Test")
                        }
                        Button(onClick = onConnectToggle, modifier = Modifier.weight(1f)) {
                            Text(if (ui.connected) "Disconnect" else "Connect")
                        }
                    }
                }
            }
        } else {
            Card(modifier = Modifier.fillMaxWidth()) {
                Column(modifier = Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text("Standalone ARTEMIS Flash Engine", style = MaterialTheme.typography.titleMedium)
                    Text(
                        text = "Multi-step observe → act → verify loop (inspired by google/artemis, Apache-2.0) running directly on-device.\nProvider: ${ui.directProvider.label}\nModel: ${ui.directModel}\nConfigure your endpoint & API key in Settings.",
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }

        // Accessibility Setup Card
        ElevatedCard(modifier = Modifier.fillMaxWidth()) {
            Column(
                modifier = Modifier.padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Icon(
                            painter = painterResource(R.drawable.ic_accessibility),
                            contentDescription = null,
                            tint = if (axReady) ReadyGreen else ConfirmAmber,
                        )
                        Text("Screen Agent Service", style = MaterialTheme.typography.titleMedium)
                    }
                    Text(
                        text = if (axReady) "Active" else "Off",
                        style = MaterialTheme.typography.labelLarge,
                        fontWeight = FontWeight.Bold,
                        color = if (axReady) ReadyGreen else ConfirmAmber,
                    )
                }
                Text(
                    text = if (axReady) {
                        "LinuxLive can capture screenshots on demand (Android 11+), read non-password UI controls, and stop instantly with Volume-Down × 2."
                    } else {
                        "On Android 13+, sideloaded APKs require:\n1. Tap App Info → ⋮ menu → Allow restricted settings.\n2. Tap Open Accessibility → enable LinuxLive Screen Agent."
                    },
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(onClick = onOpenAccessibility, modifier = Modifier.weight(1f)) {
                        Text("Open Accessibility")
                    }
                    OutlinedButton(onClick = onOpenAppInfo) {
                        Text("App Info")
                    }
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SettingsTab(
    ui: LinuxLiveUiState,
    onThemeChange: (ThemeMode) -> Unit,
    onDynamicColorChange: (Boolean) -> Unit,
    onSpeakToggle: (Boolean) -> Unit,
    onAllowAllRisksChange: (Boolean) -> Unit,
    onDirectProviderChange: (DirectProvider) -> Unit,
    onDirectConfigSave: (String, String, String) -> Unit,
) {
    val context = LocalContext.current
    var baseUrl by remember(ui.directBaseUrl) { mutableStateOf(ui.directBaseUrl) }
    var model by remember(ui.directModel) { mutableStateOf(ui.directModel) }
    var apiKey by remember(ui.directApiKey) { mutableStateOf(ui.directApiKey) }
    var savedNote by remember { mutableStateOf(false) }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        // Appearance
        ElevatedCard(modifier = Modifier.fillMaxWidth()) {
            Column(modifier = Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text("Appearance (Material 3)", style = MaterialTheme.typography.titleMedium)
                SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                    ThemeMode.entries.forEachIndexed { idx, mode ->
                        SegmentedButton(
                            selected = ui.themeMode == mode,
                            onClick = { onThemeChange(mode) },
                            shape = SegmentedButtonDefaults.itemShape(idx, ThemeMode.entries.size),
                            label = { Text(mode.label) },
                        )
                    }
                }
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text("Dynamic Color (Material You)", style = MaterialTheme.typography.bodyLarge)
                            Text("Adapt accent colors to your wallpaper", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                        Switch(checked = ui.dynamicColor, onCheckedChange = onDynamicColorChange)
                    }
                }
            }
        }

        // Voice & Safety
        ElevatedCard(modifier = Modifier.fillMaxWidth()) {
            Column(modifier = Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text("Voice & Safety", style = MaterialTheme.typography.titleMedium)
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(modifier = Modifier.weight(1f)) {
                        Text("Speak replies out loud (TTS)", style = MaterialTheme.typography.bodyLarge)
                        Text("Arabic & English via Android TextToSpeech", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    Switch(checked = ui.speakReplies, onCheckedChange = onSpeakToggle)
                }
                HorizontalDivider()
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(modifier = Modifier.weight(1f)) {
                        Text("Allow all risky actions", style = MaterialTheme.typography.bodyLarge)
                        Text(
                            "Auto-approve Safety Gate prompts (password fields stay blocked; Volume-Down×2 still stops)",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    Switch(checked = ui.allowAllRisks, onCheckedChange = onAllowAllRisksChange)
                }
                HorizontalDivider()
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Icon(Icons.Rounded.Warning, contentDescription = null, tint = ConfirmAmber, modifier = Modifier.size(18.dp))
                    Text(
                        text = "Emergency stop: press Volume-Down twice within 1 second. Password fields are always stripped before leaving the device.",
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }

        // Direct AI standalone config
        var providerMenuExpanded by remember { mutableStateOf(false) }
        var modelMenuExpanded by remember { mutableStateOf(false) }
        val presets = ui.directProvider.presetModels
        var useCustomModel by remember(ui.directProvider, ui.directModel) {
            mutableStateOf(ui.directModel.isNotBlank() && ui.directModel !in presets)
        }
        ElevatedCard(modifier = Modifier.fillMaxWidth()) {
            Column(modifier = Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text("Direct AI (No PC Required)", style = MaterialTheme.typography.titleMedium)

                // Provider dropdown (all standalone 2026 providers)
                Box(modifier = Modifier.fillMaxWidth()) {
                    OutlinedTextField(
                        value = ui.directProvider.label,
                        onValueChange = {},
                        readOnly = true,
                        label = { Text("Provider") },
                        trailingIcon = { Icon(Icons.Rounded.KeyboardArrowDown, contentDescription = null) },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    Box(
                        modifier = Modifier
                            .matchParentSize()
                            .clickable { providerMenuExpanded = true },
                    )
                    DropdownMenu(
                        expanded = providerMenuExpanded,
                        onDismissRequest = { providerMenuExpanded = false },
                    ) {
                        DirectProvider.entries.forEach { p ->
                            DropdownMenuItem(
                                text = { Text(p.label) },
                                onClick = {
                                    providerMenuExpanded = false
                                    savedNote = false
                                    useCustomModel = false
                                    onDirectProviderChange(p)
                                },
                            )
                        }
                    }
                }

                // Model dropdown (current Dec 2026 presets + Custom…)
                Box(modifier = Modifier.fillMaxWidth()) {
                    OutlinedTextField(
                        value = if (useCustomModel) "Custom model…" else model.ifBlank { ui.directProvider.defaultModel },
                        onValueChange = {},
                        readOnly = true,
                        label = { Text("Model") },
                        trailingIcon = { Icon(Icons.Rounded.KeyboardArrowDown, contentDescription = null) },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    Box(
                        modifier = Modifier
                            .matchParentSize()
                            .clickable { modelMenuExpanded = true },
                    )
                    DropdownMenu(
                        expanded = modelMenuExpanded,
                        onDismissRequest = { modelMenuExpanded = false },
                    ) {
                        presets.forEach { preset ->
                            DropdownMenuItem(
                                text = { Text(preset) },
                                onClick = {
                                    modelMenuExpanded = false
                                    useCustomModel = false
                                    model = preset
                                    savedNote = false
                                },
                            )
                        }
                        HorizontalDivider()
                        DropdownMenuItem(
                            text = { Text("Custom model…") },
                            onClick = {
                                modelMenuExpanded = false
                                useCustomModel = true
                                savedNote = false
                            },
                        )
                    }
                }

                if (useCustomModel) {
                    OutlinedTextField(
                        value = model,
                        onValueChange = { model = it; savedNote = false },
                        label = { Text("Custom Model ID") },
                        placeholder = { Text("Enter any model ID (e.g. ${ui.directProvider.defaultModel})") },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }

                OutlinedTextField(
                    value = baseUrl,
                    onValueChange = { baseUrl = it; savedNote = false },
                    label = { Text("Base URL") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = apiKey,
                    onValueChange = { apiKey = it; savedNote = false },
                    label = {
                        Text(
                            if (ui.directProvider.requiresKey) {
                                "API Key (stored locally)"
                            } else {
                                "API Key (optional for local server)"
                            },
                        )
                    },
                    visualTransformation = PasswordVisualTransformation(),
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = if (savedNote) "Saved" else "API ${Build.VERSION.SDK_INT} · ${context.packageName}",
                        style = MaterialTheme.typography.labelSmall,
                        color = if (savedNote) ReadyGreen else MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Button(
                        onClick = {
                            onDirectConfigSave(baseUrl, model, apiKey)
                            savedNote = true
                        },
                    ) {
                        Text("Save")
                    }
                }
            }
        }

        // About
        Card(modifier = Modifier.fillMaxWidth()) {
            Row(
                modifier = Modifier.padding(16.dp),
                verticalAlignment = Alignment.Top,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Icon(Icons.Rounded.Info, contentDescription = null, tint = MaterialTheme.colorScheme.primary)
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text("LinuxLive v0.9.20", style = MaterialTheme.typography.titleMedium)
                    Text(
                        text = "Android Material 3 & Linux GNOME HIG port of mustafabushra/WINDOLIVE (MIT License). Zero trackers; keys stay on your device.",
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }
    }
}
