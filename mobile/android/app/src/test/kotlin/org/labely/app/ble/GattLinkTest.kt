package org.labely.app.ble

import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CyclicBarrier
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicReference
import kotlin.concurrent.thread
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import org.labely.ffi.BleException

/**
 * The GATT operation queue against a fake [GattPort] (#153): no radio and no sleeping. A time-out
 * is a zero wait, and a test that needs an operation in flight holds its callback back.
 */
class GattLinkTest {
    /** Records every call; each operation answers through its handler, by default with success. */
    private class FakeGatt : GattPort {
        lateinit var events: GattEvents
        val calls = CopyOnWriteArrayList<String>()

        /** Every started operation, for a test thread to wait on. */
        val started = LinkedBlockingQueue<String>()
        var deviceName: String? = "B21-fake"
        var characteristic = true
        var cccd = true
        var notification = true
        var onConnect: () -> Boolean = { events.onConnected(OK); true }
        var onDiscover: () -> Boolean = { events.onServicesDiscovered(OK); true }
        var onMtu: (Int) -> Boolean = { events.onMtuChanged(it, OK); true }
        var onCccd: () -> Boolean = { events.onDescriptorWrite(OK); true }
        var onWrite: (ByteArray) -> Boolean? = { events.onCharacteristicWrite(OK); true }
        var onDisconnect: () -> Unit = {}
        var onSetNotification: () -> Unit = {}

        private fun call(name: String) {
            calls += name
            started += name
        }

        override val address = "AA:BB:CC:DD:EE:FF"

        override fun name(): String? = deviceName

        override fun connect(events: GattEvents): Boolean {
            this.events = events
            call("connect")
            return onConnect()
        }

        override fun discoverServices(): Boolean {
            call("discover")
            return onDiscover()
        }

        override fun selectCharacteristic(): Boolean {
            call("select")
            return characteristic
        }

        override fun requestMtu(mtu: Int): Boolean {
            call("mtu:$mtu")
            return onMtu(mtu)
        }

        override fun setNotification(): Boolean {
            call("notify")
            onSetNotification()
            return notification
        }

        override fun hasCccd(): Boolean = cccd

        override fun writeCccd(): Boolean {
            call("cccd")
            return onCccd()
        }

        override fun write(bytes: ByteArray): Boolean? {
            call("write:${bytes.joinToString(",")}")
            return onWrite(bytes)
        }

        override fun disconnect() {
            call("disconnect")
            onDisconnect()
        }

        override fun close() = call("close")

        fun count(name: String) = calls.count { it == name }

        fun awaitStarted(name: String) {
            assertEquals(name, started.poll(WAIT_S, TimeUnit.SECONDS))
        }
    }

    private class FakeSink : GattSink {
        val pushed = CopyOnWriteArrayList<List<Byte>>()
        val drops = AtomicInteger()

        override fun push(bytes: ByteArray) {
            pushed += bytes.toList()
        }

        override fun disconnected() {
            drops.incrementAndGet()
        }
    }

    private val gatt = FakeGatt()
    private val sink = FakeSink()

    /** Nothing waits: an operation whose callback has not come by the time it started timed out. */
    private val noWait = GattTiming(connectMs = 0, opMs = 0, busyRetries = 3, busyWaitMs = 0)

    /** For tests that answer from another thread; long enough never to fire. */
    private val patient = GattTiming(connectMs = 60_000, opMs = 60_000, busyRetries = 3, busyWaitMs = 0)

    private fun open(timing: GattTiming = noWait): GattLink = GattLink.open(gatt, sink, timing).also { gatt.started.clear() }

    private inline fun <reified E : BleException> failsWith(detail: String, block: () -> Unit) {
        try {
            block()
        } catch (e: BleException) {
            assertTrue("expected ${E::class.simpleName}, got $e", e is E)
            assertTrue("expected \"$detail\" in \"${e.message}\"", e.message.orEmpty().contains(detail))
            return
        }
        fail("expected ${E::class.simpleName}")
    }

    /** Run [block] on its own thread; the result is its exception, or null. */
    private fun async(block: () -> Unit): Pair<Thread, AtomicReference<Throwable?>> {
        val error = AtomicReference<Throwable?>()
        return thread { runCatching(block).onFailure(error::set) } to error
    }

    private fun Thread.joined() {
        join(WAIT_S * 1000)
        assertTrue("thread still running", !isAlive)
    }

    /** Wait until the thread is parked on the queue lock, without sleeping. */
    private fun Thread.awaitBlocked() {
        val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(WAIT_S)
        while (state != Thread.State.WAITING && state != Thread.State.TIMED_WAITING) {
            assertTrue("thread never blocked", System.nanoTime() < deadline && isAlive)
            Thread.onSpinWait()
        }
    }

    @Test
    fun connectsDiscoversSubscribesWritesNotifiesAndDisconnects() {
        val link = GattLink.open(gatt, sink, noWait)
        assertEquals(listOf("connect", "discover", "select", "mtu:247", "notify", "cccd"), gatt.calls.toList())
        assertEquals(244u, link.mtu())
        assertEquals("B21-fake", link.name())

        link.write(byteArrayOf(1, 2, 3))
        assertEquals("write:1,2,3", gatt.calls.last())

        gatt.events.onNotification(byteArrayOf(9, 8))
        assertEquals(listOf(listOf<Byte>(9, 8)), sink.pushed.toList())

        link.disconnect()
        assertEquals(listOf("disconnect", "close"), gatt.calls.takeLast(2))
        assertEquals("a disconnect the engine asked for is not a lost link", 0, sink.drops.get())
    }

    @Test
    fun aSecondWriteWaitsForTheFirstCallback() {
        val link = open(patient)
        gatt.onWrite = { true } // the callback is the test's to send
        val (first, firstError) = async { link.write(byteArrayOf(1)) }
        gatt.awaitStarted("write:1")
        val (second, secondError) = async { link.write(byteArrayOf(2)) }
        second.awaitBlocked()
        assertEquals("the second write started before the first finished", 0, gatt.count("write:2"))

        gatt.events.onCharacteristicWrite(OK)
        first.joined()
        gatt.awaitStarted("write:2")
        gatt.events.onCharacteristicWrite(OK)
        second.joined()

        assertNull(firstError.get())
        assertNull(secondError.get())
        assertEquals(listOf("write:1", "write:2"), gatt.calls.filter { it.startsWith("write") })
    }

    @Test
    fun aFailedWriteIsAnErrorAndTheNextWriteStillRuns() {
        val link = open()
        gatt.onWrite = { gatt.events.onCharacteristicWrite(133); true }
        failsWith<BleException.Failed>("write failed with GATT status 133") { link.write(byteArrayOf(1)) }

        gatt.onWrite = { false }
        failsWith<BleException.Failed>("write could not start") { link.write(byteArrayOf(2)) }

        gatt.onWrite = { throw SecurityException("revoked") }
        failsWith<BleException.PermissionDenied>("Bluetooth permission") { link.write(byteArrayOf(3)) }

        gatt.onWrite = { gatt.events.onCharacteristicWrite(OK); true }
        link.write(byteArrayOf(4))
        assertEquals("write:4", gatt.calls.last())
    }

    @Test
    fun aBusyControllerIsRetriedAndGivenUpOnAfterTheLimit() {
        val link = open()
        var busy = 2
        gatt.onWrite = { if (busy-- > 0) null else { gatt.events.onCharacteristicWrite(OK); true } }
        link.write(byteArrayOf(5))
        assertEquals(3, gatt.count("write:5"))

        gatt.onWrite = { null }
        failsWith<BleException.Failed>("write could not start") { link.write(byteArrayOf(6)) }
        assertEquals(noWait.busyRetries, gatt.count("write:6"))
    }

    @Test
    fun aDropInMidWriteFailsItReportsTheLossOnceAndCloses() {
        val link = open(patient)
        gatt.onWrite = { true }
        val (writer, error) = async { link.write(byteArrayOf(1)) }
        gatt.awaitStarted("write:1")

        gatt.events.onDisconnected()
        writer.joined()

        val e = error.get()
        assertTrue("expected NotFound, got $e", e is BleException.NotFound)
        assertEquals(1, sink.drops.get())
        assertEquals(1, gatt.count("close"))

        // The link stays closed: nothing reaches the radio and the loss is not reported again.
        failsWith<BleException.NotFound>("printer disconnected") { link.write(byteArrayOf(2)) }
        assertEquals(0, gatt.count("write:2"))
        gatt.events.onDisconnected()
        assertEquals(1, sink.drops.get())
    }

    @Test
    fun disconnectInMidWriteFailsItWithoutReportingALoss() {
        val link = open(patient)
        gatt.onWrite = { true }
        val (writer, error) = async { link.write(byteArrayOf(1)) }
        gatt.awaitStarted("write:1")

        link.disconnect()
        writer.joined()

        assertTrue("expected NotFound, got ${error.get()}", error.get() is BleException.NotFound)
        assertEquals(0, sink.drops.get())
        assertEquals(listOf("disconnect", "close"), gatt.calls.takeLast(2))
    }

    @Test
    fun aWriteThatTimesOutClosesTheLinkAndReportsItLostOnce() {
        val link = open()
        gatt.onWrite = { true } // no callback: the zero wait times out
        failsWith<BleException.Failed>("write timed out") { link.write(byteArrayOf(1)) }
        assertEquals(listOf("write:1", "disconnect", "close"), gatt.calls.takeLast(3))
        assertEquals(1, sink.drops.get())

        gatt.events.onCharacteristicWrite(OK) // late: no operation is pending

        // Android answers the disconnect; the loss was already reported.
        gatt.events.onDisconnected()
        link.disconnect()
        assertEquals(1, sink.drops.get())
    }

    @Test
    fun theLateCallbackOfATimedOutWriteDoesNotCompleteTheNextWrite() {
        // The late callback of write 1 arrives while write 2 would be waiting for its own (#183).
        for (late in listOf(OK, 133)) {
            val port = FakeGatt()
            val link = GattLink.open(port, sink, noWait)
            port.onWrite = { true }
            failsWith<BleException.Failed>("write timed out") { link.write(byteArrayOf(1)) }

            port.onWrite = { port.events.onCharacteristicWrite(late); true }
            failsWith<BleException.NotFound>("printer disconnected") { link.write(byteArrayOf(2)) }
            assertEquals("the next write reached the radio", 0, port.count("write:2"))
        }
    }

    @Test
    fun aWriteWaitingBehindOneThatTimesOutFindsTheLinkClosed() {
        val link = open(GattTiming(connectMs = 60_000, opMs = 300, busyRetries = 3, busyWaitMs = 0))
        gatt.onWrite = { true }
        val (first, firstError) = async { link.write(byteArrayOf(1)) }
        gatt.awaitStarted("write:1")
        val (second, secondError) = async { link.write(byteArrayOf(2)) }
        first.joined()
        second.joined()
        gatt.events.onCharacteristicWrite(OK) // the late callback of the first write

        assertTrue("expected Failed, got ${firstError.get()}", firstError.get() is BleException.Failed)
        assertTrue("expected NotFound, got ${secondError.get()}", secondError.get() is BleException.NotFound)
        assertEquals(0, gatt.count("write:2"))
        assertEquals(1, sink.drops.get())
    }

    @Test
    fun aCallbackOfAnotherOperationDoesNotFinishAWrite() {
        val link = open()
        gatt.onWrite = { gatt.events.onServicesDiscovered(OK); gatt.events.onDescriptorWrite(OK); true }
        failsWith<BleException.Failed>("write timed out") { link.write(byteArrayOf(1)) }
    }

    @Test
    fun aConnectionThatTimesOutIsClosed() {
        gatt.onConnect = { true }
        failsWith<BleException.Failed>("connect timed out") { GattLink.open(gatt, sink, noWait) }
        assertEquals(listOf("connect", "disconnect", "close"), gatt.calls.toList())
        assertEquals(0, sink.drops.get())
    }

    @Test
    fun everyOpenStepThatTimesOutFailsTheOpen() {
        fun opening(arrange: FakeGatt.() -> Unit): FakeGatt = FakeGatt().also {
            it.arrange()
            failsWith<BleException.Failed>("timed out") { GattLink.open(it, sink, noWait) }
            assertEquals(listOf("disconnect", "close"), it.calls.takeLast(2))
        }
        opening { onDiscover = { true } }
        opening { onCccd = { true } }
    }

    @Test
    fun aFailedConnectionIsAnErrorAndClosed() {
        gatt.onConnect = { gatt.events.onConnected(133); true }
        failsWith<BleException.Failed>("connect failed with GATT status 133") { GattLink.open(gatt, sink, noWait) }
        assertEquals(listOf("connect", "disconnect", "close"), gatt.calls.toList())
    }

    @Test
    fun aConnectionAndroidRefusesNeedsNoClosing() {
        gatt.onConnect = { false }
        failsWith<BleException.Failed>("connect could not start") { GattLink.open(gatt, sink, noWait) }
        assertEquals(listOf("connect"), gatt.calls.toList())
    }

    @Test
    fun aPrinterThatDropsWhileConnectingIsNotFoundAndNotALostLink() {
        gatt.onConnect = { gatt.events.onDisconnected(); true }
        failsWith<BleException.NotFound>("printer disconnected") { GattLink.open(gatt, sink, noWait) }
        assertEquals(0, sink.drops.get())
        assertTrue(gatt.count("close") >= 1)
    }

    @Test
    fun failedDiscoveryAndAMissingPrinterServiceFailTheOpen() {
        gatt.onDiscover = { gatt.events.onServicesDiscovered(129); true }
        failsWith<BleException.Failed>("service discovery failed with GATT status 129") { GattLink.open(gatt, sink, noWait) }

        val other = FakeGatt().apply { characteristic = false }
        failsWith<BleException.NotFound>("AA:BB:CC:DD:EE:FF has no NIIMBOT printer service") { GattLink.open(other, sink, noWait) }
        assertEquals(listOf("connect", "discover", "select", "disconnect", "close"), other.calls.toList())
    }

    @Test
    fun aRefusedMtuKeepsTheDefaultPayload() {
        gatt.onMtu = { gatt.events.onMtuChanged(it, 4); true }
        assertEquals(20u, open().mtu())

        val silent = FakeGatt().apply { onMtu = { true } } // times out
        assertEquals(20u, GattLink.open(silent, sink, noWait).mtu())
        assertEquals("cccd", silent.calls.last())

        val tiny = FakeGatt().apply { onMtu = { events.onMtuChanged(10, OK); true } }
        assertEquals("never below the ATT default", 20u, GattLink.open(tiny, sink, noWait).mtu())
    }

    @Test
    fun subscribingFailsTheOpenWhenItCannotBeEnabled() {
        gatt.notification = false
        failsWith<BleException.Failed>("could not enable notifications") { GattLink.open(gatt, sink, noWait) }

        val refused = FakeGatt().apply { onCccd = { events.onDescriptorWrite(3); true } }
        failsWith<BleException.Failed>("enabling notifications failed with GATT status 3") { GattLink.open(refused, sink, noWait) }

        val bare = FakeGatt().apply { cccd = false }
        GattLink.open(bare, sink, noWait)
        assertEquals("no descriptor, nothing to write", 0, bare.count("cccd"))
    }

    @Test
    fun aRevokedPermissionIsUnavailable() {
        gatt.onConnect = { throw SecurityException("revoked") }
        failsWith<BleException.PermissionDenied>("Bluetooth permission") { GattLink.open(gatt, sink, noWait) }
    }

    @Test
    fun callbacksAfterCloseAreIgnored() {
        val link = open()
        link.disconnect()
        val calls = gatt.calls.size

        gatt.events.onNotification(byteArrayOf(1))
        gatt.events.onCharacteristicWrite(OK)
        gatt.events.onServicesDiscovered(OK)
        gatt.events.onMtuChanged(100, OK)
        gatt.events.onDescriptorWrite(OK)
        gatt.events.onConnected(OK)
        gatt.events.onDisconnected()

        assertTrue(sink.pushed.isEmpty())
        assertEquals(0, sink.drops.get())
        failsWith<BleException.NotFound>("printer disconnected") { link.write(byteArrayOf(1)) }
        // The late disconnect callback closes the client again, which Android allows.
        assertEquals(listOf("close"), gatt.calls.drop(calls))
    }

    @Test
    fun aSecondDisconnectIsSafe() {
        val link = open()
        link.disconnect()
        link.disconnect()
        assertEquals(0, sink.drops.get())

        val dropped = FakeGatt()
        val other = GattLink.open(dropped, sink, noWait)
        dropped.events.onDisconnected()
        other.disconnect()
        other.disconnect()
        assertEquals(1, sink.drops.get())
    }

    @Test
    fun aDisconnectThatThrowsStillFailsThePendingWrite() {
        val link = open(patient)
        gatt.onWrite = { true }
        val (writer, error) = async { link.write(byteArrayOf(1)) }
        gatt.awaitStarted("write:1")
        // A revoked permission makes BluetoothGatt.disconnect throw.
        gatt.onDisconnect = { throw SecurityException("revoked") }
        link.disconnect()
        writer.joined()
        assertTrue("expected NotFound, got ${error.get()}", error.get() is BleException.NotFound)
    }

    @Test
    fun aDropAfterTheLastOpenStepFailsTheOpen() {
        gatt.cccd = false
        gatt.onSetNotification = { gatt.events.onDisconnected() }
        failsWith<BleException.NotFound>("printer disconnected") { GattLink.open(gatt, sink, noWait) }
        assertEquals(0, sink.drops.get())
    }

    @Test
    fun aBusyWriteStopsWhenTheLinkCloses() {
        val link = open()
        gatt.onWrite = { link.disconnect(); null }
        failsWith<BleException.NotFound>("printer disconnected") { link.write(byteArrayOf(1)) }
        assertEquals(1, gatt.count("write:1"))
    }

    @Test
    fun aLossSeenByTwoThreadsIsReportedOnce() {
        repeat(500) {
            val port = FakeGatt()
            val drops = FakeSink()
            GattLink.open(port, drops, noWait)
            val barrier = CyclicBarrier(2)
            val racers = List(2) {
                thread {
                    barrier.await()
                    port.events.onDisconnected()
                }
            }
            racers.forEach { it.joined() }
            assertEquals(1, drops.drops.get())
        }
    }

    @Test
    fun theNameFallsBackToTheAddress() {
        val link = open()
        gatt.deviceName = null
        assertEquals("AA:BB:CC:DD:EE:FF", link.name())
    }

    private companion object {
        const val OK = GattLink.GATT_SUCCESS
        const val WAIT_S = 10L
    }
}
