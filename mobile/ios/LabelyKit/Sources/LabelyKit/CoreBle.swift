import CoreBluetooth
import Foundation
import LabelyFFI

/// The shell's BLE stack for the engine (ADR-0025, ADR-0032), over CoreBluetooth. Rust calls it
/// from its own threads and every call blocks until done. Framing, chunking and the printer
/// protocol stay in Rust.
///
/// All CoreBluetooth state lives on `queue`, which is also the central's delegate queue. Rust
/// threads reach it with `queue.sync`, and wait for callbacks with semaphores, never on `queue`.
/// Only the Bluetooth state is also kept outside it, for the main thread.
// swiftlint:disable:next unsafe_concurrency - its state lives on `queue`
public final class CoreBle: NSObject, NativeBle, CBCentralManagerDelegate, @unchecked Sendable {
    let queue = DispatchQueue(label: "labely-ble")
    private var central: CBCentralManager?
    private let state = BluetoothState()
    /// Peripherals seen in a scan, kept so `connect` can find them and CoreBluetooth keeps them.
    private var seen: [UUID: CBPeripheral] = [:]
    private var found: [UUID: BleDevice] = [:]
    private var prefixes: [String] = []
    private let links = BleLinks()

    /// How long to wait for Bluetooth to report its state; the first use waits for the
    /// permission prompt.
    private static let stateTimeout: TimeInterval = 60

    override public init() {
        super.init()
    }

    /// Why Bluetooth cannot be used now, or nil when it can (or is not known yet): the cause
    /// of a `device_unavailable` (#101). Never asks for the permission.
    public var problem: BluetoothProblem? {
        switch CBManager.authorization {
        case .denied, .restricted: return .denied
        default: break
        }
        return state.current == .poweredOff ? .off : nil
    }

    // MARK: NativeBle

    public func scan(timeoutMs: UInt64, namePrefixes: [String]) throws -> [BleDevice] {
        let central = try ready()
        queue.sync {
            found = [:]
            prefixes = namePrefixes
            central.scanForPeripherals(withServices: nil, options: [CBCentralManagerScanOptionAllowDuplicatesKey: false])
        }
        Thread.sleep(forTimeInterval: Double(timeoutMs) / 1000)
        return queue.sync {
            if central.isScanning { central.stopScan() }
            return found.values.sorted { ($0.rssi ?? .min) > ($1.rssi ?? .min) }
        }
    }

    public func connect(id: String, sink: BleNotifySink) throws -> NativeBleLink {
        let central = try ready()
        guard let uuid = UUID(uuidString: id) else {
            throw BleError.NotFound(detail: "not a peripheral identifier: \(id)")
        }
        let link: CoreBleLink? = queue.sync {
            guard let p = seen[uuid] ?? central.retrievePeripherals(withIdentifiers: [uuid]).first else { return nil }
            seen[uuid] = p
            let link = CoreBleLink(port: CorePeripheralPort(central: central, peripheral: p), sink: sink, queue: queue)
            links.add(link, for: uuid)
            return link
        }
        guard let link else { throw BleError.NotFound(detail: "no Bluetooth device \(id)") }
        do {
            try link.open()
        } catch {
            link.disconnect()
            throw error
        }
        return link
    }

    /// The central once Bluetooth is on; otherwise `PoweredOff`, `PermissionDenied` or
    /// `Unavailable`.
    private func ready() throws -> CBCentralManager {
        let central = queue.sync { () -> CBCentralManager in
            if let c = self.central { return c }
            // Creating the central asks for the Bluetooth permission the first time.
            let c = CBCentralManager(delegate: self, queue: queue)
            self.central = c
            return c
        }
        switch state.settled(timeout: Self.stateTimeout) {
        case .poweredOn:
            return central
        case .unauthorized:
            throw BleError.PermissionDenied(detail: "Bluetooth permission not granted")
        case .poweredOff:
            throw BleError.PoweredOff(detail: "Bluetooth is off")
        case .unsupported:
            throw BleError.Unavailable(detail: "no Bluetooth on this device")
        default:
            throw BleError.Unavailable(detail: "Bluetooth did not become ready")
        }
    }

    // MARK: CBCentralManagerDelegate (on `queue`)

    public func centralManagerDidUpdateState(_ central: CBCentralManager) {
        state.set(central.state)
        // Turning Bluetooth off drops every link without a disconnect callback.
        if central.state != .poweredOn { links.dropAll() }
    }

    public func centralManager(
        _ central: CBCentralManager,
        didDiscover peripheral: CBPeripheral,
        advertisementData: [String: Any],
        rssi RSSI: NSNumber
    ) {
        let name = advertisementData[CBAdvertisementDataLocalNameKey] as? String ?? peripheral.name ?? ""
        let services = (advertisementData[CBAdvertisementDataServiceUUIDsKey] as? [CBUUID] ?? []).map(\.uuidString)
        guard Gatt.scanMatches(name: name, services: services, prefixes: prefixes) else { return }
        seen[peripheral.identifier] = peripheral
        // 127 means the RSSI is not available.
        let rssi = RSSI.intValue == 127 ? nil : Int16(clamping: RSSI.intValue)
        found[peripheral.identifier] = BleDevice(id: peripheral.identifier.uuidString, name: name, rssi: rssi)
    }

    public func centralManager(_ central: CBCentralManager, didConnect peripheral: CBPeripheral) {
        links[peripheral.identifier]?.complete(.connect, nil)
    }

    public func centralManager(_ central: CBCentralManager, didFailToConnect peripheral: CBPeripheral, error: Error?) {
        links[peripheral.identifier]?.complete(.connect, error ?? BleError.Failed(detail: "connect failed"))
    }

    public func centralManager(
        _ central: CBCentralManager,
        didDisconnectPeripheral peripheral: CBPeripheral,
        error: Error?
    ) {
        links.didDisconnect(peripheral.identifier)
    }
}

/// The central's state, readable from any thread without waiting for the Bluetooth queue.
// swiftlint:disable:next unsafe_concurrency - `changed` guards `state`
final class BluetoothState: @unchecked Sendable {
    private let changed = NSCondition()
    private var state = CBManagerState.unknown

    var current: CBManagerState { changed.withLock { state } }

    func set(_ new: CBManagerState) {
        changed.withLock {
            state = new
            changed.broadcast()
        }
    }

    /// The state once it is neither unknown nor resetting, or whatever it is after `timeout`.
    func settled(timeout: TimeInterval) -> CBManagerState {
        let deadline = Date(timeIntervalSinceNow: timeout)
        return changed.withLock {
            while state == .unknown || state == .resetting {
                if !changed.wait(until: deadline) { break }
            }
            return state
        }
    }
}

/// The link of each peripheral. CoreBluetooth names only the peripheral in its callbacks, so
/// this keeps those of an earlier link away from a later one. All of it runs on the links' queue.
// swiftlint:disable:next unsafe_concurrency - used only on the links' queue
final class BleLinks: @unchecked Sendable {
    private var links: [UUID: CoreBleLink] = [:]

    subscript(id: UUID) -> CoreBleLink? { links[id] }

    /// Make `link` the one for `id` until it disconnects or drops.
    func add(_ link: CoreBleLink, for id: UUID) {
        links[id] = link
        link.onDisconnect = { [weak self] link in
            if self?.links[id] === link { self?.links[id] = nil }
        }
    }

    func didDisconnect(_ id: UUID) {
        guard let link = links[id] else { return }
        if link.connected {
            links[id] = nil
            link.dropped()
        } else {
            // The end of the previous connection: this one has not been made yet.
            link.resumeConnecting()
        }
    }

    func dropAll() {
        let all = links.values
        links = [:]
        for link in all { link.dropped() }
    }
}

/// The CoreBluetooth calls a link makes, so its state machine runs against a fake (#153).
/// `CorePeripheralPort` forwards them to `CBCentralManager` and `CBPeripheral`. Every call is
/// on the link's queue; the results come back through `CoreBleLink.complete` and `received`.
protocol BlePeripheralPort: AnyObject {
    var identifier: String { get }
    var name: String? { get }
    /// Connect, and send the peripheral's callbacks to `link`.
    func connect(_ link: CoreBleLink)
    /// Ask for the connection again if the request was lost.
    func resumeConnecting()
    func cancelConnection()
    func discoverServices()
    /// How many of the discovered services can hold the printer characteristic.
    func knownServiceCount() -> Int
    /// Discover the characteristics of known service `index`.
    func discoverCharacteristics(service index: Int)
    /// The characteristics of the known services, as `Gatt.pick` takes them.
    func candidates() -> [(service: String, characteristic: String, usable: Bool)]
    /// Make candidate `index` the printer characteristic and enable its notifications.
    func subscribe(candidate index: Int)
    var maximumWriteLength: Int { get }
    var canSendWriteWithoutResponse: Bool { get }
    /// Write to the printer characteristic without response.
    func write(_ bytes: Data)
}

/// Where a link delivers notifications and a dropped connection: the engine's `BleNotifySink`.
protocol BleLinkSink {
    func push(bytes: Data)
    func disconnected()
}

extension BleNotifySink: BleLinkSink {}

/// One connected printer. One operation runs at a time (`ops`): it is started on `queue`, and
/// the caller blocks until its delegate callback arrives, with a timeout.
// swiftlint:disable:next unsafe_concurrency - its state lives on `queue`
final class CoreBleLink: NativeBleLink, @unchecked Sendable {
    enum Op: String { case connect, services, characteristics, notify, ready }

    private final class Pending {
        let op: Op
        let done = DispatchSemaphore(value: 0)
        var error: Error?
        var disconnected = false

        init(_ op: Op) { self.op = op }
    }

    private static let defaultPayload = 20

    private let port: BlePeripheralPort
    private let sink: BleLinkSink
    private let queue: DispatchQueue
    private let connectTimeout: TimeInterval
    private let opTimeout: TimeInterval
    private let ops = NSLock()

    // State below is only touched on `queue`.
    private var pending: Pending?
    private var subscribed = false
    private var payload = defaultPayload
    private(set) var connected = false
    private var opened = false
    private var closed = false
    /// Called on `queue` when the engine disconnects the link.
    var onDisconnect: ((CoreBleLink) -> Void)?

    /// The timeouts are parameters so tests need not wait for them.
    init(
        port: BlePeripheralPort,
        sink: BleLinkSink,
        queue: DispatchQueue,
        connectTimeout: TimeInterval = 15,
        opTimeout: TimeInterval = 5
    ) {
        self.port = port
        self.sink = sink
        self.queue = queue
        self.connectTimeout = connectTimeout
        self.opTimeout = opTimeout
    }

    /// Connect, find the printer characteristic and subscribe. iOS negotiates the MTU itself.
    func open() throws {
        ops.lock()
        defer { ops.unlock() }
        try op(.connect, connectTimeout) { self.port.connect(self) }
        try op(.services, opTimeout) { self.port.discoverServices() }
        let services = queue.sync { port.knownServiceCount() }
        for s in 0..<services {
            try op(.characteristics, opTimeout) { self.port.discoverCharacteristics(service: s) }
        }
        guard let chosen = queue.sync(execute: { Gatt.pick(port.candidates()) }) else {
            throw BleError.NotFound(detail: "\(port.identifier) has no NIIMBOT printer service")
        }
        try op(.notify, opTimeout) {
            self.subscribed = true
            self.port.subscribe(candidate: chosen)
        }
        queue.sync {
            payload = port.maximumWriteLength
            opened = true
        }
    }

    /// Start one operation on `queue` and wait for its callback. Holds `ops`.
    private func op(_ kind: Op, _ timeout: TimeInterval, start: @escaping () -> Void) throws {
        let p = Pending(kind)
        let alive = queue.sync {
            if closed { return false }
            pending = p
            start()
            return true
        }
        guard alive else { throw BleError.NotFound(detail: "printer disconnected") }
        let result = p.done.wait(timeout: .now() + timeout)
        queue.sync { if pending === p { pending = nil } }
        if result == .timedOut { throw BleError.Failed(detail: "\(kind.rawValue) timed out") }
        if p.disconnected { throw BleError.NotFound(detail: "printer disconnected") }
        if let e = p.error { throw BleError.Failed(detail: "\(kind.rawValue) failed: \(e.localizedDescription)") }
    }

    /// Finish the pending operation `kind`. On `queue`.
    func complete(_ kind: Op, _ error: Error?) {
        guard let p = pending, p.op == kind else { return }
        if kind == .connect, error == nil { connected = true }
        p.error = error
        p.done.signal()
    }

    /// The peripheral's previous connection ended while this one was being made. On `queue`.
    func resumeConnecting() {
        if pending?.op == .connect { port.resumeConnecting() }
    }

    /// A notification of the printer characteristic. On `queue`.
    func received(_ value: Data) {
        // A notification still in flight when the link closes is not the engine's any more.
        if !closed { sink.push(bytes: value) }
    }

    /// The link dropped without `disconnect`. On `queue`.
    func dropped() {
        let notify = opened && !closed
        closed = true
        if let p = pending {
            p.disconnected = true
            p.done.signal()
        }
        if notify { sink.disconnected() }
    }

    // MARK: NativeBleLink

    func write(bytes: Data) throws {
        ops.lock()
        defer { ops.unlock() }
        while true {
            let sent = try queue.sync { () throws -> Bool in
                guard !closed, subscribed else { throw BleError.NotFound(detail: "printer disconnected") }
                guard port.canSendWriteWithoutResponse else { return false }
                port.write(bytes)
                return true
            }
            if sent { return }
            // The controller's buffer is full: wait until it can take more.
            try op(.ready, opTimeout) {
                if self.port.canSendWriteWithoutResponse { self.complete(.ready, nil) }
            }
        }
    }

    func mtu() -> UInt32 {
        UInt32(max(queue.sync { payload }, Self.defaultPayload))
    }

    func name() -> String {
        queue.sync { port.name } ?? port.identifier
    }

    func disconnect() {
        queue.sync {
            // After a drop there is nothing to cancel, and the peripheral may already be
            // connected again through a newer link.
            if !closed { port.cancelConnection() }
            closed = true
            onDisconnect?(self)
            if let p = pending {
                p.disconnected = true
                p.done.signal()
            }
        }
    }
}

/// `BlePeripheralPort` over CoreBluetooth: it only forwards calls and delegate callbacks, so
/// `CoreBleLink` holds every decision. All of it runs on the central's queue.
// swiftlint:disable:next unsafe_concurrency - used only on the central's queue
final class CorePeripheralPort: NSObject, BlePeripheralPort, CBPeripheralDelegate, @unchecked Sendable {
    private let central: CBCentralManager
    private let peripheral: CBPeripheral
    private weak var link: CoreBleLink?
    private var services: [CBService] = []
    private var characteristics: [CBCharacteristic] = []
    private var characteristic: CBCharacteristic?

    init(central: CBCentralManager, peripheral: CBPeripheral) {
        self.central = central
        self.peripheral = peripheral
        super.init()
    }

    var identifier: String { peripheral.identifier.uuidString }
    var name: String? { peripheral.name }

    func connect(_ link: CoreBleLink) {
        self.link = link
        peripheral.delegate = self
        central.connect(peripheral)
    }

    func resumeConnecting() {
        if peripheral.state == .disconnected { central.connect(peripheral) }
    }

    func cancelConnection() {
        central.cancelPeripheralConnection(peripheral)
    }

    func discoverServices() {
        peripheral.discoverServices(nil)
    }

    func knownServiceCount() -> Int {
        services = (peripheral.services ?? []).filter { Gatt.isKnownService($0.uuid.uuidString) }
        return services.count
    }

    func discoverCharacteristics(service index: Int) {
        peripheral.discoverCharacteristics(nil, for: services[index])
    }

    func candidates() -> [(service: String, characteristic: String, usable: Bool)] {
        let all = services.flatMap { s in (s.characteristics ?? []).map { (s, $0) } }
        characteristics = all.map(\.1)
        return all.map { s, c in
            let p = c.properties
            let usable = !p.isDisjoint(with: [.notify, .indicate]) && p.contains(.writeWithoutResponse)
            return (service: s.uuid.uuidString, characteristic: c.uuid.uuidString, usable: usable)
        }
    }

    func subscribe(candidate index: Int) {
        let chosen = characteristics[index]
        characteristic = chosen
        peripheral.setNotifyValue(true, for: chosen)
    }

    var maximumWriteLength: Int { peripheral.maximumWriteValueLength(for: .withoutResponse) }
    var canSendWriteWithoutResponse: Bool { peripheral.canSendWriteWithoutResponse }

    func write(_ bytes: Data) {
        guard let characteristic else { return }
        peripheral.writeValue(bytes, for: characteristic, type: .withoutResponse)
    }

    // MARK: CBPeripheralDelegate (on the central's queue)

    func peripheral(_ peripheral: CBPeripheral, didDiscoverServices error: Error?) {
        link?.complete(.services, error)
    }

    func peripheral(_ peripheral: CBPeripheral, didDiscoverCharacteristicsFor service: CBService, error: Error?) {
        link?.complete(.characteristics, error)
    }

    func peripheral(_ peripheral: CBPeripheral, didUpdateNotificationStateFor characteristic: CBCharacteristic, error: Error?) {
        link?.complete(.notify, error)
    }

    func peripheral(_ peripheral: CBPeripheral, didUpdateValueFor characteristic: CBCharacteristic, error: Error?) {
        guard error == nil, characteristic == self.characteristic, let value = characteristic.value else { return }
        link?.received(value)
    }

    func peripheralIsReady(toSendWriteWithoutResponse peripheral: CBPeripheral) {
        link?.complete(.ready, nil)
    }
}
