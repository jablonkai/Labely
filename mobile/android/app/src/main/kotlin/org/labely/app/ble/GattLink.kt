package org.labely.app.ble

import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.withLock
import org.labely.ffi.BleException
import org.labely.ffi.NativeBleLink

/**
 * The Android GATT calls [GattLink] makes, so its state machine runs on the JVM against a fake
 * (#153). [AndroidGattPort] forwards them to `BluetoothGatt`. A call that starts an operation
 * returns whether it started; its result arrives on [GattEvents].
 */
internal interface GattPort {
    val address: String

    /** The advertised name, if Android knows one. */
    fun name(): String?

    /** `connectGatt`; false when Android gives no GATT client. */
    fun connect(events: GattEvents): Boolean

    fun discoverServices(): Boolean

    /** Pick the printer characteristic from the discovered services; false when there is none. */
    fun selectCharacteristic(): Boolean

    fun requestMtu(mtu: Int): Boolean

    /** Route the characteristic's notifications to this client (a local call, no callback). */
    fun setNotification(): Boolean

    /** Whether the characteristic has a Client Characteristic Configuration descriptor. */
    fun hasCccd(): Boolean

    /** Write the CCCD to enable notifications, or indications when it cannot notify. */
    fun writeCccd(): Boolean

    /** Start a write-without-response; null while the controller's buffer is full. */
    fun write(bytes: ByteArray): Boolean?

    fun disconnect()

    fun close()
}

/** The GATT callbacks [GattLink] reacts to; `status` is a raw GATT status, 0 for success. */
internal interface GattEvents {
    fun onConnected(status: Int)

    fun onDisconnected()

    fun onServicesDiscovered(status: Int)

    fun onMtuChanged(mtu: Int, status: Int)

    fun onDescriptorWrite(status: Int)

    fun onCharacteristicWrite(status: Int)

    fun onNotification(value: ByteArray)
}

/** Where a link delivers notifications and a dropped connection: the engine's `BleNotifySink`. */
internal interface GattSink {
    fun push(bytes: ByteArray)

    fun disconnected()
}

/** How long [GattLink] waits; tests shorten it instead of sleeping. */
internal class GattTiming(
    val connectMs: Long = 15_000L,
    val opMs: Long = 5_000L,
    val busyRetries: Int = 200,
    val busyWaitMs: Long = 5L,
)

/**
 * One connected printer. Android allows one outstanding GATT operation per connection, so every
 * operation goes through [op]: it holds the queue lock, starts the operation and blocks until
 * its callback arrives (ADR-0027).
 *
 * A callback carries no id, so it is matched to the pending operation by type alone. A write
 * whose callback did not come in time therefore ends the link ([lost]): its callback may still
 * arrive, and on an open link it would complete the next write (#183).
 */
internal class GattLink private constructor(
    private val port: GattPort,
    private val sink: GattSink,
    private val timing: GattTiming,
) : NativeBleLink, GattEvents {
    private enum class Op { CONNECT, DISCOVER, MTU, DESCRIPTOR, WRITE }

    private enum class State { OPENING, OPEN, CLOSED }

    private class Pending(val op: Op) {
        val done = CountDownLatch(1)

        @Volatile var status = STATUS_UNSET
    }

    private val queue = ReentrantLock()

    @Volatile private var pending: Pending? = null

    /** Set once `connectGatt` gave a GATT client: there is something to write to and to close. */
    @Volatile private var connecting = false

    @Volatile private var payload = DEFAULT_PAYLOAD

    /**
     * Callbacks, the writer and `disconnect` run on threads of their own. Whoever takes the
     * link from OPEN to CLOSED reports it lost (or not), so that happens exactly once.
     */
    private val state = AtomicReference(State.OPENING)

    private val closed get() = state.get() == State.CLOSED

    override fun onConnected(status: Int) = complete(Op.CONNECT, status)

    override fun onDisconnected() {
        val notify = state.getAndSet(State.CLOSED) == State.OPEN
        failPending()
        runCatching { guard { port.close() } }
        if (notify) sink.disconnected()
    }

    override fun onServicesDiscovered(status: Int) = complete(Op.DISCOVER, status)

    override fun onMtuChanged(mtu: Int, status: Int) {
        if (status == GATT_SUCCESS) payload = mtu - ATT_HEADER
        complete(Op.MTU, status)
    }

    override fun onDescriptorWrite(status: Int) = complete(Op.DESCRIPTOR, status)

    override fun onCharacteristicWrite(status: Int) = complete(Op.WRITE, status)

    override fun onNotification(value: ByteArray) {
        // A notification still in flight when the link closes is not the engine's any more.
        if (!closed) sink.push(value)
    }

    /** End the operation in flight; call it after the link is marked closed, see [op]. */
    private fun failPending() {
        pending?.let { it.status = STATUS_DISCONNECTED; it.done.countDown() }
    }

    private fun complete(op: Op, status: Int) {
        val p = pending ?: return
        if (p.op != op) return
        p.status = status
        p.done.countDown()
    }

    /** Start one GATT operation and wait for its callback; returns the GATT status. */
    private fun op(op: Op, timeoutMs: Long, start: () -> Boolean): Int = queue.withLock {
        val p = Pending(op)
        pending = p
        try {
            // After `pending` is set: a link closing meanwhile either shows here or ends `p`.
            if (closed && op != Op.CONNECT) throw BleException.NotFound("printer disconnected")
            if (!guard(start)) throw BleException.Failed("${op.name.lowercase()} could not start")
            if (!p.done.await(timeoutMs, TimeUnit.MILLISECONDS)) {
                // Still under the queue lock, so a write waiting for it finds the link closed.
                if (op == Op.WRITE) lost()
                throw BleException.Failed("${op.name.lowercase()} timed out")
            }
            if (p.status == STATUS_DISCONNECTED) throw BleException.NotFound("printer disconnected")
            p.status
        } finally {
            pending = null
        }
    }

    /**
     * Give the link up after a write timed out: close it and report it lost, so the engine
     * reconnects and the callback still owed meets a closed link.
     */
    private fun lost() {
        val notify = state.getAndSet(State.CLOSED) == State.OPEN
        runCatching {
            guard {
                port.disconnect()
                port.close()
            }
        }
        if (notify) sink.disconnected()
    }

    private fun open() {
        val connected = op(Op.CONNECT, timing.connectMs) {
            connecting = port.connect(this)
            connecting
        }
        if (connected != GATT_SUCCESS) throw BleException.Failed("connect failed with GATT status $connected")
        check(op(Op.DISCOVER, timing.opMs) { port.discoverServices() }, "service discovery")
        if (!port.selectCharacteristic()) {
            throw BleException.NotFound("${port.address} has no NIIMBOT printer service")
        }
        // A larger MTU is an optimisation: on failure the default 20-byte payload stays.
        runCatching { op(Op.MTU, timing.opMs) { port.requestMtu(REQUESTED_MTU) } }
        enableNotifications()
        // Dropped after the last step: nobody was told, so the open fails.
        if (!state.compareAndSet(State.OPENING, State.OPEN)) throw BleException.NotFound("printer disconnected")
    }

    private fun enableNotifications() {
        if (!port.setNotification()) throw BleException.Failed("could not enable notifications")
        if (!port.hasCccd()) return
        check(op(Op.DESCRIPTOR, timing.opMs) { port.writeCccd() }, "enabling notifications")
    }

    override fun write(bytes: ByteArray) {
        if (!connecting) throw BleException.NotFound("printer disconnected")
        val status = op(Op.WRITE, timing.opMs) { startWrite(bytes) }
        check(status, "write")
    }

    /** Start a write-without-response, retrying while the controller's buffer is full. */
    private fun startWrite(bytes: ByteArray): Boolean {
        repeat(timing.busyRetries) {
            if (closed) throw BleException.NotFound("printer disconnected")
            val started = port.write(bytes)
            if (started != null) return started
            Thread.sleep(timing.busyWaitMs)
        }
        return false
    }

    override fun mtu(): UInt = payload.coerceAtLeast(DEFAULT_PAYLOAD).toUInt()

    override fun name(): String = runCatching { guard { port.name() } }.getOrNull() ?: port.address

    override fun disconnect() {
        state.set(State.CLOSED)
        if (!connecting) return
        runCatching {
            guard {
                port.disconnect()
                port.close()
            }
        }
        failPending()
    }

    private fun check(status: Int, what: String) {
        if (status != GATT_SUCCESS) throw BleException.Failed("$what failed with GATT status $status")
    }

    companion object {
        /** `BluetoothGatt.GATT_SUCCESS`. */
        const val GATT_SUCCESS = 0
        private const val STATUS_UNSET = Int.MIN_VALUE
        private const val STATUS_DISCONNECTED = Int.MIN_VALUE + 1
        private const val ATT_HEADER = 3
        private const val DEFAULT_PAYLOAD = 20
        private const val REQUESTED_MTU = 247

        /** Connect, find the printer characteristic, raise the MTU and subscribe. */
        fun open(port: GattPort, sink: GattSink, timing: GattTiming = GattTiming()): GattLink {
            val link = GattLink(port, sink, timing)
            try {
                link.open()
            } catch (e: Throwable) {
                link.disconnect()
                throw e
            }
            return link
        }
    }
}
