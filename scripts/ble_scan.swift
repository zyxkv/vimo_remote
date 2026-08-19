import CoreBluetooth
import Foundation

final class Scanner: NSObject, CBCentralManagerDelegate {
    private var central: CBCentralManager!
    private var seen = Set<UUID>()

    func start() {
        central = CBCentralManager(delegate: self, queue: .main)
    }

    func centralManagerDidUpdateState(_ central: CBCentralManager) {
        let names = [
            0: "unknown", 1: "resetting", 2: "unsupported",
            3: "unauthorized", 4: "poweredOff", 5: "poweredOn",
        ]
        fputs("BT state: \(names[central.state.rawValue] ?? "\(central.state.rawValue)")\n", stderr)
        guard central.state == .poweredOn else { return }
        central.scanForPeripherals(
            withServices: nil,
            options: [CBCentralManagerScanOptionAllowDuplicatesKey: false]
        )
        fputs("scanning 20s — hold HOME + MENU on the remote now\n", stderr)
    }

    func centralManager(
        _ central: CBCentralManager,
        didDiscover peripheral: CBPeripheral,
        advertisementData: [String: Any],
        rssi RSSI: NSNumber
    ) {
        if !seen.insert(peripheral.identifier).inserted { return }
        let advertised = advertisementData[CBAdvertisementDataLocalNameKey] as? String
        let name = peripheral.name ?? advertised ?? "(no name)"
        let services = (advertisementData[CBAdvertisementDataServiceUUIDsKey] as? [CBUUID] ?? [])
            .map(\.uuidString)
            .joined(separator: ",")
        print("\(RSSI) dBm\t\(name)\t\(peripheral.identifier.uuidString)\t\(services)")
        fflush(stdout)
    }
}

let scanner = Scanner()
scanner.start()
RunLoop.main.run(until: Date().addingTimeInterval(20))
