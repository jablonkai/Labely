import CoreBluetooth
import Foundation
import LabelyFFI
import Testing

@testable import LabelyKit

/// A peripheral that records every call and answers through its handlers, by default with
/// success, on the link's queue as CoreBluetooth does.
private final class FakePeripheral: BlePeripheralPort, @unchecked Sendable {
    static let niimbot = (service: Gatt.niimbotService, characteristic: "bef8d6c9-9c21-4c9e-b632-bd58c1009f9f", usable: true)

    weak var link: CoreBleLink?
    var calls: [String] = []
    var deviceName: String? = "B21-fake"
    var services = 1
    var found: [(service: String, characteristic: String, usable: Bool)] = [niimbot]
    var writeLength = 182
    var canSend = true
    /// Called when a write finds the buffer full, for a test to know the link is waiting.
    var onFull: () -> Void = {}
    var onConnect: (CoreBleLink) -> Void = { $0.complete(.connect, nil) }
    var onServices: (CoreBleLink) -> Void = { $0.complete(.services, nil) }
    var onCharacteristics: (CoreBleLink) -> Void = { $0.complete(.characteristics, nil) }
    var onSubscribe: (CoreBleLink) -> Void = { $0.complete(.notify, nil) }

    let identifier = "6F1B7C2E-0000-4000-8000-000000000001"
    var name: String? { deviceName }

    func connect(_ link: CoreBleLink) {
        self.link = link
        calls.append("connect")
        onConnect(link)
    }

    func resumeConnecting() { calls.append("resume") }
    func cancelConnection() { calls.append("cancel") }

    func discoverServices() {
        calls.append("services")
        link.map(onServices)
    }

    func knownServiceCount() -> Int { services }

    func discoverCharacteristics(service index: Int) {
        calls.append("characteristics:\(index)")
        link.map(onCharacteristics)
    }

    func candidates() -> [(service: String, characteristic: String, usable: Bool)] { found }

    func subscribe(candidate index: Int) {
        calls.append("subscribe:\(index)")
        link.map(onSubscribe)
    }

    var maximumWriteLength: Int { writeLength }

    var canSendWriteWithoutResponse: Bool {
        if !canSend { onFull() }
        return canSend
    }

    func write(_ bytes: Data) { calls.append("write:\(bytes.map(String.init).joined(separator: ","))") }

    var writes: [String] { calls.filter { $0.hasPrefix("write") } }
}

private final class FakeSink: BleLinkSink, @unchecked Sendable {
    var pushed: [Data] = []
    var drops = 0

    func push(bytes: Data) { pushed.append(bytes) }
    func disconnected() { drops += 1 }
}

private struct Refused: Error {}

/// The link's operation queue against a fake peripheral (#153): no radio and no sleeping. A
/// time-out is a zero wait, and a test that needs an operation in flight holds its callback back.
struct BleLinkTests {
    private let queue = DispatchQueue(label: "ble-link-tests")
    private let peripheral = FakePeripheral()
    private let sink = FakeSink()

    /// `patient` links are answered from another thread; the others time out at once.
    private func link(_ p: FakePeripheral? = nil, patient: Bool = false) -> CoreBleLink {
        let t: TimeInterval = patient ? 60 : 0
        return CoreBleLink(port: p ?? peripheral, sink: sink, queue: queue, connectTimeout: t, opTimeout: t)
    }

    private func opened(patient: Bool = false) throws -> CoreBleLink {
        let l = link(patient: patient)
        try l.open()
        return l
    }

    private func detail(_ body: () throws -> Void) -> String {
        do {
            try body()
            return "no error"
        } catch let e as BleError {
            switch e {
            case let .NotFound(detail): return "NotFound: \(detail)"
            case let .Failed(detail): return "Failed: \(detail)"
            case let .Unavailable(detail): return "Unavailable: \(detail)"
            case let .PoweredOff(detail): return "PoweredOff: \(detail)"
            case let .PermissionDenied(detail): return "PermissionDenied: \(detail)"
            }
        } catch {
            return "other: \(error)"
        }
    }

    /// Run `body` on its own thread; `wait()` on the result joins it.
    private func async(_ body: @escaping @Sendable () -> Void) -> DispatchSemaphore {
        let done = DispatchSemaphore(value: 0)
        Thread.detachNewThread {
            body()
            done.signal()
        }
        return done
    }

    private func joined(_ done: DispatchSemaphore) -> Bool {
        done.wait(timeout: .now() + 10) == .success
    }

    @Test func connectsDiscoversSubscribesWritesNotifiesAndDisconnects() throws {
        let l = try opened()
        #expect(peripheral.calls == ["connect", "services", "characteristics:0", "subscribe:0"])
        #expect(l.mtu() == 182)
        #expect(l.name() == "B21-fake")

        try l.write(bytes: Data([1, 2, 3]))
        #expect(peripheral.calls.last == "write:1,2,3")

        queue.sync { l.received(Data([9, 8])) }
        #expect(sink.pushed == [Data([9, 8])])

        l.disconnect()
        #expect(peripheral.calls.last == "cancel")
        #expect(sink.drops == 0, "a disconnect the engine asked for is not a lost link")
    }

    @Test func picksThePreferredCharacteristicAcrossServices() throws {
        peripheral.services = 2
        peripheral.found = [
            (service: Gatt.niimbotService, characteristic: "bef8d6c9-9c21-4c9e-b632-bd58c1009f9f", usable: false),
            FakePeripheral.niimbot,
        ]
        _ = try opened()
        #expect(peripheral.calls == ["connect", "services", "characteristics:0", "characteristics:1", "subscribe:1"])
    }

    @Test func aFullBufferHoldsTheWriteAndTheNextOneUntilItIsReady() throws {
        let l = try opened(patient: true)
        let waiting = DispatchSemaphore(value: 0)
        peripheral.canSend = false
        peripheral.onFull = { waiting.signal() }

        let p = peripheral
        let first = async { try? l.write(bytes: Data([1])) }
        // The first write asks twice: before sending, and when it starts waiting.
        #expect(waiting.wait(timeout: .now() + 10) == .success)
        #expect(waiting.wait(timeout: .now() + 10) == .success)
        let second = async { try? l.write(bytes: Data([2])) }
        #expect(queue.sync { p.writes } == [])

        queue.sync {
            p.onFull = {}
            p.canSend = true
            l.complete(.ready, nil)
        }
        #expect(joined(first))
        #expect(joined(second))
        #expect(queue.sync { p.writes } == ["write:1", "write:2"])
    }

    @Test func aBufferThatNeverEmptiesTimesOutAndTheNextWriteStillRuns() throws {
        let l = try opened()
        peripheral.canSend = false
        #expect(detail { try l.write(bytes: Data([1])) } == "Failed: ready timed out")

        queue.sync { l.complete(.ready, nil) } // late: no operation is pending
        peripheral.canSend = true
        try l.write(bytes: Data([2]))
        #expect(peripheral.writes == ["write:2"])
    }

    @Test func aBufferThatEmptiedMeanwhileDoesNotWait() throws {
        let l = try opened()
        var asked = 0
        peripheral.canSend = false
        // Full for the first check only: the wait sees it ready and returns at once.
        peripheral.onFull = { [peripheral] in
            asked += 1
            peripheral.canSend = true
        }
        try l.write(bytes: Data([7]))
        #expect(asked == 1)
        #expect(peripheral.writes == ["write:7"])
    }

    @Test func aDropInMidWriteFailsItAndReportsTheLossOnce() throws {
        let l = try opened(patient: true)
        let waiting = DispatchSemaphore(value: 0)
        peripheral.canSend = false
        peripheral.onFull = { waiting.signal() }
        let failure = FakeSink()
        let detailOf = detail
        let writer = async { failure.pushed.append(Data(detailOf { try l.write(bytes: Data([1])) }.utf8)) }
        #expect(waiting.wait(timeout: .now() + 10) == .success)
        #expect(waiting.wait(timeout: .now() + 10) == .success)

        queue.sync { l.dropped() }
        #expect(joined(writer))
        #expect(failure.pushed.map { String(decoding: $0, as: UTF8.self) } == ["NotFound: printer disconnected"])
        #expect(sink.drops == 1)

        // The link stays closed: nothing reaches the radio and the loss is not reported again.
        peripheral.canSend = true
        #expect(detail { try l.write(bytes: Data([2])) } == "NotFound: printer disconnected")
        #expect(peripheral.writes == [])
        queue.sync { l.dropped() }
        #expect(sink.drops == 1)
    }

    @Test func disconnectInMidWriteFailsItWithoutReportingALoss() throws {
        let l = try opened(patient: true)
        let waiting = DispatchSemaphore(value: 0)
        peripheral.canSend = false
        peripheral.onFull = { waiting.signal() }
        let failure = FakeSink()
        let detailOf = detail
        let writer = async { failure.pushed.append(Data(detailOf { try l.write(bytes: Data([1])) }.utf8)) }
        #expect(waiting.wait(timeout: .now() + 10) == .success)
        #expect(waiting.wait(timeout: .now() + 10) == .success)

        l.disconnect()
        #expect(joined(writer))
        #expect(failure.pushed.map { String(decoding: $0, as: UTF8.self) } == ["NotFound: printer disconnected"])
        #expect(sink.drops == 0)
        #expect(peripheral.calls.last == "cancel")
    }

    @Test func everyOpenStepThatTimesOutFailsTheOpen() {
        func opening(_ arrange: (FakePeripheral) -> Void) -> String {
            let p = FakePeripheral()
            arrange(p)
            let l = link(p)
            return detail { try l.open() }
        }
        #expect(opening { $0.onConnect = { _ in } } == "Failed: connect timed out")
        #expect(opening { $0.onServices = { _ in } } == "Failed: services timed out")
        #expect(opening { $0.onCharacteristics = { _ in } } == "Failed: characteristics timed out")
        #expect(opening { $0.onSubscribe = { _ in } } == "Failed: notify timed out")
        // A callback of another operation does not finish the pending one.
        #expect(opening { $0.onServices = { $0.complete(.notify, nil) } } == "Failed: services timed out")
    }

    @Test func aFailedStepIsAnErrorAndAMissingPrinterServiceIsNotFound() {
        peripheral.onConnect = { $0.complete(.connect, Refused()) }
        #expect(detail { try link().open() }.hasPrefix("Failed: connect failed: "))

        let refused = FakePeripheral()
        refused.onSubscribe = { $0.complete(.notify, Refused()) }
        #expect(detail { try link(refused).open() }.hasPrefix("Failed: notify failed: "))

        let other = FakePeripheral()
        other.found = [(service: "180F", characteristic: "2A19", usable: true)]
        #expect(detail { try link(other).open() } == "NotFound: \(other.identifier) has no NIIMBOT printer service")
        #expect(other.calls == ["connect", "services", "characteristics:0"])
    }

    @Test func aPrinterThatDropsWhileConnectingIsNotFoundAndNotALostLink() {
        peripheral.onConnect = { $0.dropped() }
        #expect(detail { try link().open() } == "NotFound: printer disconnected")
        #expect(sink.drops == 0)
    }

    @Test func aWriteBeforeTheLinkIsOpenIsNotFound() {
        let l = link()
        #expect(detail { try l.write(bytes: Data([1])) } == "NotFound: printer disconnected")
        #expect(peripheral.calls == [])
    }

    @Test func thePayloadIsNeverBelowTheAttDefault() throws {
        peripheral.writeLength = 8
        #expect(try opened().mtu() == 20)
    }

    @Test func callbacksAfterCloseAreIgnored() throws {
        let l = try opened()
        l.disconnect()
        let calls = peripheral.calls

        queue.sync {
            l.received(Data([1]))
            l.complete(.ready, nil)
            l.complete(.connect, nil)
            l.complete(.notify, Refused())
            l.dropped()
        }
        #expect(sink.pushed == [])
        #expect(sink.drops == 0)
        #expect(detail { try l.write(bytes: Data([1])) } == "NotFound: printer disconnected")
        #expect(detail { try l.open() } == "NotFound: printer disconnected")
        #expect(peripheral.calls == calls)
    }

    @Test func aSecondDisconnectIsSafe() throws {
        let l = try opened()
        l.disconnect()
        l.disconnect()
        #expect(sink.drops == 0)

        let p = FakePeripheral()
        let other = link(p)
        try other.open()
        queue.sync { other.dropped() }
        other.disconnect()
        other.disconnect()
        #expect(sink.drops == 1)
    }

    @Test func aLateDisconnectOfTheOldLinkLeavesTheNewOneAlone() throws {
        let id = UUID()
        let links = BleLinks()
        let old = link()
        queue.sync { links.add(old, for: id) }
        try old.open()
        old.disconnect()
        #expect(queue.sync { links[id] } == nil)

        // The new link asks to connect; only then does CoreBluetooth report the old one's end.
        let p = FakePeripheral()
        p.onConnect = { l in
            links.didDisconnect(id)
            l.complete(.connect, nil)
        }
        let new = link(p)
        queue.sync { links.add(new, for: id) }
        try new.open()
        #expect(p.calls == ["connect", "resume", "services", "characteristics:0", "subscribe:0"])
        #expect(queue.sync { links[id] } === new)
        #expect(sink.drops == 0)

        // Closing the old link again removes nothing; a drop of the new one is reported.
        old.disconnect()
        #expect(queue.sync { links[id] } === new)
        queue.sync { links.didDisconnect(id) }
        #expect(sink.drops == 1)
        #expect(queue.sync { links[id] } == nil)
    }

    @Test func closingADroppedLinkDoesNotCancelTheNextConnection() throws {
        let l = try opened()
        queue.sync { l.dropped() }
        l.disconnect()
        #expect(!peripheral.calls.contains("cancel"))
    }

    @Test func aFailedOpenLeavesNoLinkBehind() {
        let id = UUID()
        let links = BleLinks()
        peripheral.onConnect = { _ in }
        let l = link()
        queue.sync { links.add(l, for: id) }
        #expect(throws: BleError.self) { try l.open() }
        l.disconnect()
        #expect(peripheral.calls == ["connect", "cancel"])
        #expect(queue.sync { links[id] } == nil)
    }

    @Test func turningBluetoothOffDropsEveryLink() throws {
        let links = BleLinks()
        let l = link()
        let id = UUID()
        queue.sync { links.add(l, for: id) }
        try l.open()
        queue.sync { links.dropAll() }
        #expect(sink.drops == 1)
        #expect(queue.sync { links[id] } == nil)
    }

    @Test func oneStateChangeWakesEveryWaiter() {
        let state = BluetoothState()
        let waiters = (0..<3).map { _ in async { _ = state.settled(timeout: 60) } }
        state.set(.resetting) // not an answer yet
        state.set(.poweredOn)
        for w in waiters { #expect(joined(w)) }
        #expect(state.current == .poweredOn)
        #expect(state.settled(timeout: 0) == .poweredOn)
    }

    @Test func aStateThatNeverSettlesTimesOut() {
        let state = BluetoothState()
        #expect(state.settled(timeout: 0) == .unknown)
        // Earlier changes do not count as an answer to a later wait.
        state.set(.poweredOn)
        state.set(.resetting)
        #expect(state.settled(timeout: 0) == .resetting)
    }

    @Test func theNameFallsBackToTheIdentifier() throws {
        let l = try opened()
        peripheral.deviceName = nil
        #expect(l.name() == peripheral.identifier)
    }
}
