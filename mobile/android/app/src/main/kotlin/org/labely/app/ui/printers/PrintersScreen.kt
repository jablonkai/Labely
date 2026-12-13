package org.labely.app.ui.printers

import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothManager
import android.content.Intent
import android.location.LocationManager
import android.net.Uri
import android.provider.Settings
import androidx.activity.compose.LocalActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.location.LocationManagerCompat
import org.labely.app.AppState
import org.labely.app.KnownPrinter
import org.labely.app.R
import org.labely.app.SIM_ADDRESS
import org.labely.app.ble.BlePermissions
import org.labely.app.ble.GateStep
import org.labely.app.ble.gateStep
import org.labely.app.ble.needsAppSettings
import org.labely.app.ble.refusal
import org.labely.app.editor.Sheet
import org.labely.app.engine.BluetoothProblem
import org.labely.app.engine.ErrorText
import org.labely.app.engine.NetworkProblem
import org.labely.app.net.LocalNetwork
import org.labely.app.net.localNetworkStep
import org.labely.app.net.needsLocalNetwork
import org.labely.app.ui.Banner
import org.labely.app.ui.Card
import org.labely.app.ui.Group
import org.labely.app.ui.IconButton
import org.labely.app.ui.IconTile
import org.labely.app.ui.LSwitch
import org.labely.app.ui.LargeTitle
import org.labely.app.ui.ListRow
import org.labely.app.ui.RowDivider
import org.labely.app.ui.SecondaryButton
import org.labely.app.ui.SectionHeader
import org.labely.app.ui.Segmented
import org.labely.app.ui.theme.Ic
import org.labely.app.ui.theme.Palette
import org.labely.app.ui.theme.Type

/**
 * Run [action] once Bluetooth permissions are granted and Bluetooth is on; a [scan] also needs
 * Location on below Android 12. A refusal Android will not ask about again, and Location being
 * off, show a button to the settings that fix it (#111). Every tap checks again, so coming
 * back from the settings needs no refresh.
 */
@Composable
fun rememberBluetoothGate(state: AppState, scan: Boolean = false, action: () -> Unit): () -> Unit {
    val context = LocalContext.current
    val activity = LocalActivity.current
    // Below Android 12 the permission is Location, and the text says so (#181).
    val denied = stringResource((refusal(GateStep.ASK_PERMISSION) ?: BluetoothProblem.DENIED).text)
    val bluetoothOff = stringResource(BluetoothProblem.OFF.text)
    val locationOff = stringResource(R.string.ble_location_off)
    val openSettings = stringResource(R.string.scan_open_settings)
    val latest by rememberUpdatedState(action)
    fun open(intent: Intent) {
        runCatching { context.startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
    }
    // Set below; the launchers and the steps call each other.
    var proceed: () -> Unit = {}
    val enable = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) {
        // Declining the prompt leaves Bluetooth off: say so instead of doing nothing (#181).
        if (context.getSystemService(BluetoothManager::class.java)?.adapter?.isEnabled == true) proceed() else state.message = bluetoothOff
    }
    val permissions = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { result ->
        val refused = result.filterValues { !it }.keys
        when {
            refused.isEmpty() -> proceed()
            activity != null && refused.any { needsAppSettings(activity.shouldShowRequestPermissionRationale(it)) } ->
                state.notify(denied, openSettings) {
                    open(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null)))
                }
            else -> state.message = denied
        }
    }
    proceed = {
        val step = gateStep(
            granted = BlePermissions.granted(context),
            bluetoothOn = context.getSystemService(BluetoothManager::class.java)?.adapter?.isEnabled != false,
            scanning = scan,
            locationOn = context.getSystemService(LocationManager::class.java)?.let(LocationManagerCompat::isLocationEnabled) != false,
        )
        when (step) {
            GateStep.ASK_PERMISSION -> permissions.launch(BlePermissions.required)
            GateStep.TURN_ON_BLUETOOTH ->
                // A device that cannot show the prompt gets the same message as a refusal.
                runCatching { enable.launch(Intent(BluetoothAdapter.ACTION_REQUEST_ENABLE)) }.onFailure { state.message = bluetoothOff }
            GateStep.TURN_ON_LOCATION -> state.notify(locationOff, openSettings) { open(Intent(Settings.ACTION_LOCATION_SOURCE_SETTINGS)) }
            GateStep.READY -> latest()
        }
    }
    return { proceed() }
}

/**
 * Run [action] once the app may reach [address] over the local network: from Android 17 a
 * `tcp:` printer needs a permission (#185). It is in the Nearby devices group, so Android grants
 * it without a prompt when Bluetooth is already allowed. A refusal Android will not ask about
 * again shows a button to the app's settings, as [rememberBluetoothGate] does.
 */
@Composable
fun rememberLocalNetworkGate(state: AppState, address: String, action: () -> Unit): () -> Unit {
    val context = LocalContext.current
    val activity = LocalActivity.current
    val denied = stringResource(NetworkProblem.DENIED.text)
    val openSettings = stringResource(R.string.scan_open_settings)
    val latest by rememberUpdatedState(action)
    val target by rememberUpdatedState(address)
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        when {
            granted -> latest()
            activity != null && needsAppSettings(activity.shouldShowRequestPermissionRationale(LocalNetwork.PERMISSION)) ->
                state.notify(denied, openSettings) {
                    val intent = Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null))
                    runCatching { context.startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
                }
            else -> state.message = denied
        }
    }
    return {
        when (localNetworkStep(target, LocalNetwork.granted(context))) {
            // A device that cannot show the prompt gets the same message as a refusal.
            GateStep.ASK_PERMISSION -> runCatching { permission.launch(LocalNetwork.PERMISSION) }.onFailure { state.message = denied }
            else -> latest()
        }
    }
}

/**
 * Connect to [address] after what its transport needs: the Bluetooth steps for a `ble:` printer,
 * the local-network permission for a `tcp:` one, nothing for the others.
 */
@Composable
fun rememberConnect(state: AppState, address: String, name: String): () -> Unit {
    val connect = { state.connect(address, name); Unit }
    val bluetooth = rememberBluetoothGate(state, action = connect)
    val network = rememberLocalNetworkGate(state, address, connect)
    return { if (address.startsWith("ble:")) bluetooth() else network() }
}

/** M8 · Nyomtatók: the connected printer, known printers and a Bluetooth scan. */
@Composable
fun PrintersScreen(state: AppState) {
    val scan = rememberBluetoothGate(state, scan = true) { state.scan() }
    LaunchedEffect(state.printer?.address) {
        state.refreshStatus()
        state.detectPaper()
    }
    val known = state.known.filter { it.address != state.printer?.address }
    val extra = if (state.debug && known.none { it.address == SIM_ADDRESS } && state.printer?.address != SIM_ADDRESS) {
        listOf(KnownPrinter(SIM_ADDRESS, stringResource(R.string.simulator)))
    } else {
        emptyList()
    }
    LazyColumn(contentPadding = PaddingValues(16.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
        item {
            LargeTitle(stringResource(R.string.tab_printers), stringResource(R.string.printers_sub)) {
                if (state.busy == AppState.SCANNING) {
                    CircularProgressIndicator(Modifier.size(28.dp), strokeWidth = 3.dp)
                } else {
                    IconButton(Ic.Search, stringResource(R.string.printers_search), scan, Palette.primary, fill = Palette.primaryTint, size = 52.dp)
                }
            }
        }
        item { ConnectedCard(state) }
        state.connectError?.let { (address, name, error) ->
            item { ConnectTips(state, address, name, error) }
        }

        if (known.isNotEmpty() || extra.isNotEmpty()) {
            item { SectionHeader(stringResource(R.string.printers_known), stringResource(R.string.printers_search), scan) }
            item {
                Group {
                    (known + extra).forEachIndexed { i, k ->
                        if (i > 0) RowDivider()
                        // A remembered printer can be forgotten; the simulator is not remembered.
                        PrinterRow(state, k.address, k.name, onForget = if (k in known) ({ state.forget(k) }) else null)
                    }
                }
            }
        }

        item { ManualAddress(state) }

        state.scanResults?.let { all ->
            val found = all.filter { d -> d.address != state.printer?.address && known.none { it.address == d.address } }
            item { SectionHeader(stringResource(R.string.printers_found)) }
            item {
                Group {
                    if (found.isEmpty()) {
                        ListRow(stringResource(R.string.printers_none_found), stringResource(R.string.printers_none_found_hint))
                    }
                    found.forEachIndexed { i, d ->
                        if (i > 0) RowDivider()
                        PrinterRow(state, d.address, d.name)
                    }
                }
            }
        }
    }
}

/** Why a connection can fail, with "Try again", as the studio's connection help. */
@Composable
private fun ConnectTips(state: AppState, address: String, name: String, error: ErrorText) {
    Card(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                IconTile(Ic.Warn, Palette.amber, Palette.amberTint)
                Column(Modifier.weight(1f)) {
                    Text(stringResource(R.string.connect_failed, name.ifEmpty { address }), style = Type.bodyStrong)
                    Text(error.text(), style = Type.caption)
                }
                IconButton(Ic.Close, stringResource(R.string.close), { state.connectError = null }, size = 36.dp)
            }
            val tips = if (address.startsWith("tcp:")) {
                // The permission only exists from Android 17; the tip would mislead below it.
                listOfNotNull(
                    R.string.connect_tip_power,
                    R.string.connect_tip_network,
                    R.string.connect_tip_local_network.takeIf { needsLocalNetwork(address) },
                    R.string.connect_tip_address,
                )
            } else {
                listOf(R.string.connect_tip_power, R.string.connect_tip_other_app, R.string.connect_tip_permission, R.string.connect_tip_distance, R.string.connect_tip_rescan)
            }
            tips.forEach { Text("• " + stringResource(it), style = Type.caption.copy(color = Palette.text2)) }
            SecondaryButton(
                stringResource(R.string.retry),
                rememberConnect(state, address, name),
                Modifier.fillMaxWidth(),
                Ic.Rotate,
                enabled = state.busy == null,
            )
        }
    }
}

/**
 * Connect by address: `tcp:<host>[:<port>]` for a network printer (a bare host is taken as
 * one), or any address the engine reads. A printer that cannot say what it is gets its model
 * from the picker, which adds `?model=<id>`.
 */
@Composable
private fun ManualAddress(state: AppState) {
    var address by remember { mutableStateOf("") }
    var model by remember { mutableStateOf("") }
    LaunchedEffect(Unit) { state.loadModels() }
    Card(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Text(stringResource(R.string.manual_address), style = Type.bodyStrong)
            Text(stringResource(R.string.manual_address_sub), style = Type.caption)
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                androidx.compose.foundation.layout.Box(Modifier.weight(1f)) {
                    org.labely.app.editor.ContentField(address, "tcp:192.168.1.50", live = true) { address = it }
                }
                SecondaryButton(
                    stringResource(R.string.connect),
                    rememberConnect(state, org.labely.app.editor.manualAddress(address, model), ""),
                    enabled = state.busy == null && address.isNotBlank(),
                )
            }
            val auto = stringResource(R.string.printer_model_auto)
            org.labely.app.editor.MenuRow(
                stringResource(R.string.printer_model),
                state.model(model)?.name ?: auto,
                listOf("" to auto) + state.modelIds.map { id -> id to (state.model(id)?.name ?: id) },
            ) { model = it }
            Text(stringResource(R.string.printer_model_auto_sub), style = Type.caption)
        }
    }
}

@Composable
fun PrinterRow(state: AppState, address: String, name: String, onForget: (() -> Unit)? = null) {
    val connecting = state.busy == address
    ListRow(
        title = name.ifEmpty { address },
        subtitle = transportName(address) + " · " + address.substringAfter(':'),
        leading = { IconTile(if (address.startsWith("ble:")) Ic.Bluetooth else Ic.Printer) },
    ) {
        if (connecting) {
            CircularProgressIndicator(Modifier.size(22.dp), strokeWidth = 2.dp)
        } else {
            val connect = rememberConnect(state, address, name)
            Text(
                stringResource(R.string.connect),
                style = Type.bodyStrong.copy(color = Palette.primary),
                modifier = Modifier.clickable(enabled = state.busy == null, onClick = connect),
            )
            if (onForget != null) IconButton(Ic.Trash, stringResource(R.string.printer_forget), onForget, Palette.muted, size = 36.dp)
        }
    }
}

@Composable
private fun transportName(address: String): String = when {
    address.startsWith("ble:") -> stringResource(R.string.transport_ble)
    address.startsWith("usb:") -> "USB"
    address.startsWith("tcp:") -> stringResource(R.string.transport_network)
    else -> stringResource(R.string.transport_sim)
}

@Composable
private fun ConnectedCard(state: AppState) {
    val p = state.printer
    Card(Modifier.fillMaxWidth()) {
        if (p == null) {
            ListRow(
                stringResource(R.string.no_printer),
                stringResource(R.string.no_printer_hint),
                leading = { IconTile(Ic.Printer, Palette.muted, Palette.bg, 56.dp) },
            )
            return@Card
        }
        Row(Modifier.padding(16.dp), horizontalArrangement = Arrangement.spacedBy(16.dp), verticalAlignment = Alignment.CenterVertically) {
            IconTile(Ic.Printer, size = 64.dp)
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(p.model?.name ?: p.name, style = Type.title.copy(fontSize = 19.sp))
                val sub = listOfNotNull(p.serial, p.firmware?.let { stringResource(R.string.firmware, it) }).joinToString(" · ")
                if (sub.isNotEmpty()) Text(sub, style = Type.caption)
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Pill(stringResource(R.string.connected), Palette.green, Palette.greenTint)
                    Pill(transportName(p.address), Palette.text2, Palette.field)
                }
            }
        }
        RowDivider()
        val status = state.printerStatus
        Row(Modifier.fillMaxWidth().padding(16.dp)) {
            Stat(stringResource(R.string.battery), status?.batteryPercent?.let { "$it%" } ?: "–", Modifier.weight(1f))
            Stat(
                stringResource(R.string.paper),
                when (status?.paperPresent) {
                    true -> stringResource(R.string.paper_loaded)
                    false -> stringResource(R.string.paper_missing)
                    null -> "–"
                },
                Modifier.weight(1f),
            )
        }
        // Lid open and no labels stop a print, so they are called out.
        if (status?.lidClosed == false) Banner(stringResource(R.string.lid_open), ok = false)
        if (status?.paperPresent == false) Banner(stringResource(R.string.no_labels), ok = false)
        p.model?.let { m ->
            Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, bottom = 16.dp)) {
                Stat(stringResource(R.string.resolution), stringResource(R.string.export_dpi, m.dpi), Modifier.weight(1f))
                Stat(stringResource(R.string.printable_width), if (m.headMm > 0) org.labely.app.ui.lengthText(Math.rint(m.headMm * 10) / 10) else "–", Modifier.weight(1f))
            }
        }
        (status?.roll)?.let { roll ->
            Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, bottom = 16.dp)) {
                Stat(stringResource(R.string.labels_left), stringResource(R.string.labels_left_of, roll.remaining, roll.total), Modifier.weight(1f))
                state.detected?.paper?.let { Stat(stringResource(R.string.paper_loaded_roll), it.name, Modifier.weight(1f)) }
            }
        }
        Row(Modifier.padding(start = 16.dp, end = 16.dp, bottom = 12.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            SecondaryButton(stringResource(R.string.calibrate), { state.calibrate() }, Modifier.weight(1f), Ic.Scan, enabled = state.busy == null)
            SecondaryButton(stringResource(R.string.disconnect), { state.disconnect() }, Modifier.weight(1f), Ic.Close, enabled = state.busy == null)
        }
        var settings by remember { mutableStateOf(false) }
        SecondaryButton(
            stringResource(R.string.printer_settings),
            { settings = true },
            Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, bottom = 16.dp),
            Ic.Settings,
        )
        if (settings) PrinterSettingsSheet(state) { settings = false }
    }
}

/**
 * The connected printer's own settings: auto power-off, power sound and Bluetooth sound, as far
 * as it reports them (`device.settings`), and calibration.
 */
@Composable
private fun PrinterSettingsSheet(state: AppState, onDismiss: () -> Unit) {
    val p = state.printer
    if (p == null) {
        LaunchedEffect(Unit) { onDismiss() }
        return
    }
    LaunchedEffect(p.address) { state.loadSettings() }
    Sheet(stringResource(R.string.printer_settings), onDismiss) {
        val s = state.printerSettings
        when {
            s == null -> Text(stringResource(R.string.loading), style = Type.caption)
            s.empty -> Text(stringResource(R.string.printer_settings_none), style = Type.caption)
            else -> Group {
                s.autoOffLevel?.let { level ->
                    // NIIMBOT printers switch off after 15, 30, 45 or 60 minutes; others only name the level.
                    val minutes = p.model?.id?.startsWith("niimbot.") == true
                    ListRow(
                        stringResource(R.string.auto_off),
                        if (minutes) stringResource(R.string.auto_off_after, level * 15) else stringResource(R.string.auto_off_level, level),
                    )
                    Segmented(
                        (1..4).map { if (minutes) (it * 15).toString() else it.toString() },
                        level - 1,
                        Modifier.padding(start = 16.dp, end = 16.dp, bottom = 14.dp),
                    ) { if (it + 1 != level) state.setSettings("auto_off_level" to it + 1) }
                }
                s.soundPower?.let { on ->
                    if (s.autoOffLevel != null) RowDivider()
                    ListRow(stringResource(R.string.sound_power), stringResource(R.string.sound_power_sub)) { LSwitch(on) { state.setSettings("sound_power" to it) } }
                }
                s.soundBluetooth?.let { on ->
                    if (s.autoOffLevel != null || s.soundPower != null) RowDivider()
                    ListRow(stringResource(R.string.sound_bluetooth), stringResource(R.string.sound_bluetooth_sub)) { LSwitch(on) { state.setSettings("sound_bluetooth" to it) } }
                }
            }
        }
        SecondaryButton(stringResource(R.string.calibrate), { state.calibrate() }, Modifier.fillMaxWidth(), Ic.Scan, enabled = state.busy == null)
    }
}

@Composable
private fun Pill(text: String, fg: Color, bg: Color) {
    Text(
        text,
        style = Type.caption.copy(color = fg, fontWeight = FontWeight.SemiBold),
        modifier = Modifier.clip(RoundedCornerShape(50)).background(bg).padding(horizontal = 10.dp, vertical = 4.dp),
    )
}

@Composable
private fun Stat(label: String, value: String, modifier: Modifier) {
    Column(modifier) {
        Text(label, style = Type.caption)
        Text(value, style = Type.title.copy(fontSize = 20.sp))
    }
}
