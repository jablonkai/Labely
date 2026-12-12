package org.labely.app.ble

import android.annotation.SuppressLint
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothGatt
import android.bluetooth.BluetoothGattCallback
import android.bluetooth.BluetoothGattCharacteristic
import android.bluetooth.BluetoothGattDescriptor
import android.bluetooth.BluetoothProfile
import android.bluetooth.BluetoothStatusCodes
import android.content.Context
import android.os.Build
import java.util.UUID

/**
 * [GattPort] over `BluetoothGatt`: it only forwards calls and callbacks and hides the API 33
 * split, so [GattLink] holds every decision. [GattLink] calls it in order: `connect`, then
 * `selectCharacteristic` after discovery, then the characteristic calls.
 */
@SuppressLint("MissingPermission") // AndroidBle checked before connecting; GattLink's guard() maps a revoked one.
internal class AndroidGattPort(
    private val context: Context,
    private val device: BluetoothDevice,
) : GattPort {
    @Volatile private var gatt: BluetoothGatt? = null

    private lateinit var characteristic: BluetoothGattCharacteristic

    override val address: String get() = device.address

    override fun name(): String? = device.name

    override fun connect(events: GattEvents): Boolean {
        gatt = device.connectGatt(context, false, Callback(events), BluetoothDevice.TRANSPORT_LE)
        return gatt != null
    }

    override fun discoverServices(): Boolean = gatt?.discoverServices() ?: false

    override fun selectCharacteristic(): Boolean {
        characteristic = Gatt.pick(gatt?.services.orEmpty()) ?: return false
        return true
    }

    override fun requestMtu(mtu: Int): Boolean = gatt?.requestMtu(mtu) ?: false

    override fun setNotification(): Boolean = gatt?.setCharacteristicNotification(characteristic, true) ?: false

    override fun hasCccd(): Boolean = cccd() != null

    override fun writeCccd(): Boolean {
        val g = gatt ?: return false
        val cccd = cccd() ?: return false
        val value =
            if (characteristic.properties and BluetoothGattCharacteristic.PROPERTY_NOTIFY != 0) {
                BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE
            } else {
                BluetoothGattDescriptor.ENABLE_INDICATION_VALUE
            }
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            g.writeDescriptor(cccd, value) == BluetoothStatusCodes.SUCCESS
        } else {
            @Suppress("DEPRECATION")
            cccd.value = value
            @Suppress("DEPRECATION")
            g.writeDescriptor(cccd)
        }
    }

    override fun write(bytes: ByteArray): Boolean? {
        val g = gatt ?: return false
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            val code = g.writeCharacteristic(characteristic, bytes, BluetoothGattCharacteristic.WRITE_TYPE_NO_RESPONSE)
            if (code == BluetoothStatusCodes.ERROR_GATT_WRITE_REQUEST_BUSY) null else code == BluetoothStatusCodes.SUCCESS
        } else {
            @Suppress("DEPRECATION")
            characteristic.writeType = BluetoothGattCharacteristic.WRITE_TYPE_NO_RESPONSE
            @Suppress("DEPRECATION")
            characteristic.value = bytes
            @Suppress("DEPRECATION")
            if (g.writeCharacteristic(characteristic)) true else null
        }
    }

    override fun disconnect() {
        gatt?.disconnect()
    }

    override fun close() {
        gatt?.close()
    }

    private fun cccd(): BluetoothGattDescriptor? = characteristic.getDescriptor(UUID.fromString(Gatt.CCCD))

    private inner class Callback(private val events: GattEvents) : BluetoothGattCallback() {
        override fun onConnectionStateChange(g: BluetoothGatt, status: Int, newState: Int) {
            // The first callback can come before connectGatt has returned the client.
            if (gatt == null) gatt = g
            if (newState == BluetoothProfile.STATE_CONNECTED) {
                events.onConnected(status)
            } else if (newState == BluetoothProfile.STATE_DISCONNECTED) {
                events.onDisconnected()
            }
        }

        override fun onServicesDiscovered(g: BluetoothGatt, status: Int) = events.onServicesDiscovered(status)

        override fun onMtuChanged(g: BluetoothGatt, mtu: Int, status: Int) = events.onMtuChanged(mtu, status)

        override fun onDescriptorWrite(g: BluetoothGatt, d: BluetoothGattDescriptor, status: Int) =
            events.onDescriptorWrite(status)

        override fun onCharacteristicWrite(g: BluetoothGatt, c: BluetoothGattCharacteristic, status: Int) =
            events.onCharacteristicWrite(status)

        override fun onCharacteristicChanged(g: BluetoothGatt, c: BluetoothGattCharacteristic, value: ByteArray) =
            events.onNotification(value)

        @Deprecated("Called instead of the three-argument overload before API 33")
        override fun onCharacteristicChanged(g: BluetoothGatt, c: BluetoothGattCharacteristic) {
            @Suppress("DEPRECATION")
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) events.onNotification(c.value ?: return)
        }
    }
}
