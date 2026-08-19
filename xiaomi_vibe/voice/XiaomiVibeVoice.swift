import CoreBluetooth
import Foundation
import Speech

enum ATVV {
    static let service = CBUUID(string: "AB5E0001-5A21-4F05-BC7D-AF01F617B664")
    static let tx = CBUUID(string: "AB5E0002-5A21-4F05-BC7D-AF01F617B664")
    static let audio = CBUUID(string: "AB5E0003-5A21-4F05-BC7D-AF01F617B664")
    static let control = CBUUID(string: "AB5E0004-5A21-4F05-BC7D-AF01F617B664")
    static let hid = CBUUID(string: "1812")
    static let deviceInfo = CBUUID(string: "180A")
    static let getCaps = Data([0x0A, 0x01, 0x00, 0x00, 0x03, 0x03])
}

final class ADPCM {
    private static let steps: [Int] = [
        7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31,
        34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97, 107, 118, 130,
        143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449,
        494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411,
        1552, 1707, 1878, 2066, 2272, 2499, 2749, 3024, 3327, 3660, 4026,
        4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493, 10442,
        11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623,
        27086, 29794, 32767,
    ]
    private static let indexDelta = [-1, -1, -1, -1, 2, 4, 6, 8]
    private var predictor = 0
    private var stepIndex = 0

    func reset(predictor: Int = 0, stepIndex: Int = 0) {
        self.predictor = min(32767, max(-32768, predictor))
        self.stepIndex = min(88, max(0, stepIndex))
    }

    func decode(_ data: Data) -> [Int16] {
        var out: [Int16] = []
        out.reserveCapacity(data.count * 2)
        for byte in data {
            out.append(nibble(Int(byte >> 4)))
            out.append(nibble(Int(byte & 0x0F)))
        }
        return out
    }

    private func nibble(_ value: Int) -> Int16 {
        let step = Self.steps[stepIndex]
        var diff = step >> 3
        if value & 1 != 0 { diff += step >> 2 }
        if value & 2 != 0 { diff += step >> 1 }
        if value & 4 != 0 { diff += step }
        predictor += (value & 8 != 0) ? -diff : diff
        predictor = min(32767, max(-32768, predictor))
        stepIndex = min(88, max(0, stepIndex + Self.indexDelta[value & 7]))
        return Int16(predictor)
    }
}

final class VoiceBridge: NSObject, CBCentralManagerDelegate, CBPeripheralDelegate {
    private var central: CBCentralManager!
    private var remote: CBPeripheral?
    private var tx: CBCharacteristic?
    private var decoder = ADPCM()
    private var pending = Data()
    private var pcm: [Int16] = []
    private var streaming = false
    private var version: UInt16 = 0x0100
    private var codec: UInt8 = 0x02
    private var frameSize = 120
    private var session: UInt8 = 0
    private var pendingSync: (Int, Int)?
    private var speechReady = false

    func start() {
        SFSpeechRecognizer.requestAuthorization { status in
            self.speechReady = (status == .authorized)
            self.log(self.speechReady ? "speech authorized" : "speech not authorized (\(status.rawValue))")
        }
        central = CBCentralManager(delegate: self, queue: .main)
    }

    func centralManagerDidUpdateState(_ central: CBCentralManager) {
        guard central.state == .poweredOn else {
            log("bluetooth state \(central.state.rawValue)")
            return
        }
        connectKnownOrScan()
    }

    private func connectKnownOrScan() {
        let known = central.retrieveConnectedPeripherals(
            withServices: [ATVV.service, ATVV.hid, ATVV.deviceInfo]
        )
        log("system connected peripherals: \(known.count)")
        if let hit = known.first(where: isRemote) {
            log("using already-connected \(hit.name ?? hit.identifier.uuidString)")
            attach(hit)
            return
        }
        log("scanning for RC003 ATVV/HID")
        central.scanForPeripherals(
            withServices: nil,
            options: [CBCentralManagerScanOptionAllowDuplicatesKey: false]
        )
    }

    private func isRemote(_ peripheral: CBPeripheral) -> Bool {
        isRemoteName(peripheral.name)
    }

    private func isRemoteName(_ name: String?) -> Bool {
        let n = name ?? ""
        return n.contains("小米") || n.contains("语音遥控")
            || n.localizedCaseInsensitiveContains("xiaomi")
            || n.localizedCaseInsensitiveContains("mi rc")
            || n.localizedCaseInsensitiveContains("rc003")
    }

    private func attach(_ peripheral: CBPeripheral) {
        guard remote == nil else { return }
        remote = peripheral
        central.stopScan()
        peripheral.delegate = self
        if peripheral.state == .connected {
            log("ble already connected, discovering services")
            peripheral.discoverServices(nil)
        } else {
            central.connect(peripheral, options: nil)
        }
    }

    func centralManager(
        _ central: CBCentralManager,
        didDiscover peripheral: CBPeripheral,
        advertisementData: [String: Any],
        rssi RSSI: NSNumber
    ) {
        let name = peripheral.name
            ?? (advertisementData[CBAdvertisementDataLocalNameKey] as? String)
            ?? ""
        let services = advertisementData[CBAdvertisementDataServiceUUIDsKey] as? [CBUUID] ?? []
        if !name.isEmpty {
            log("saw \(name) rssi=\(RSSI)")
        }
        let match = isRemoteName(name) || services.contains(ATVV.service)
        guard match else { return }
        log("found \(name.isEmpty ? "RC003" : name)")
        attach(peripheral)
    }

    func centralManager(_ central: CBCentralManager, didConnect peripheral: CBPeripheral) {
        log("ble connected, discovering services")
        peripheral.discoverServices(nil)
    }

    func centralManager(_ central: CBCentralManager, didFailToConnect peripheral: CBPeripheral, error: Error?) {
        log("connect failed \(error?.localizedDescription ?? "")")
    }

    func centralManager(_ central: CBCentralManager, didDisconnectPeripheral peripheral: CBPeripheral, error: Error?) {
        log("disconnected, retrying")
        remote = nil
        tx = nil
        streaming = false
        central.connect(peripheral, options: nil)
    }

    func peripheral(_ peripheral: CBPeripheral, didDiscoverServices error: Error?) {
        let ids = (peripheral.services ?? []).map(\.uuid.uuidString).joined(separator: ",")
        log("services [\(ids)]")
        guard let service = peripheral.services?.first(where: { $0.uuid == ATVV.service }) else {
            log("ATVV service missing")
            return
        }
        peripheral.discoverCharacteristics([ATVV.tx, ATVV.audio, ATVV.control], for: service)
    }

    func peripheral(_ peripheral: CBPeripheral, didDiscoverCharacteristicsFor service: CBService, error: Error?) {
        for ch in service.characteristics ?? [] {
            if ch.uuid == ATVV.tx { tx = ch }
            if ch.uuid == ATVV.audio || ch.uuid == ATVV.control {
                peripheral.setNotifyValue(true, for: ch)
            }
        }
        if tx != nil { write(ATVV.getCaps) }
    }

    func peripheral(
        _ peripheral: CBPeripheral,
        didUpdateValueFor characteristic: CBCharacteristic,
        error: Error?
    ) {
        guard error == nil, let data = characteristic.value, !data.isEmpty else { return }
        if characteristic.uuid == ATVV.control {
            handleControl(Array(data))
        } else if characteristic.uuid == ATVV.audio {
            handleAudio(data)
        }
    }

    private func handleControl(_ bytes: [UInt8]) {
        switch bytes[0] {
        case 0x0B:
            if bytes.count >= 7 {
                version = UInt16(bytes[1]) << 8 | UInt16(bytes[2])
                let codecs = bytes[3]
                codec = (codecs & 0x02 != 0) ? 0x02 : 0x01
                let size = Int(bytes[5]) << 8 | Int(bytes[6])
                frameSize = size == 0 ? 120 : size
                log("caps version=\(version) codec=\(codec) frame=\(frameSize)")
            }
        case 0x08:
            write(micOpen())
            log("mic open")
        case 0x04:
            if bytes.count >= 4 { session = bytes[3] }
            decoder.reset()
            pending.removeAll()
            pcm.removeAll()
            pendingSync = nil
            streaming = true
            log("record start")
        case 0x00:
            streaming = false
            log("record stop samples=\(pcm.count)")
            transcribe()
        case 0x0A:
            guard bytes.count >= 7 else { return }
            let pred = Int(Int16(bitPattern: UInt16(bytes[4]) << 8 | UInt16(bytes[5])))
            pendingSync = (pred, Int(bytes[6]))
            pending.removeAll()
        default:
            break
        }
    }

    private func handleAudio(_ data: Data) {
        guard streaming else { return }
        pending.append(data)
        while pending.count >= frameSize {
            let frame = pending.prefix(frameSize)
            pending.removeSubrange(0..<frameSize)
            if let sync = pendingSync {
                decoder.reset(predictor: sync.0, stepIndex: sync.1)
                pendingSync = nil
            }
            pcm.append(contentsOf: decoder.decode(Data(frame)))
        }
    }

    private func micOpen() -> Data {
        version >= 0x0100 ? Data([0x0C, 0x00]) : Data([0x0C, 0x00, codec])
    }

    private func write(_ data: Data) {
        guard let remote, let tx else { return }
        let type: CBCharacteristicWriteType = tx.properties.contains(.writeWithoutResponse) ? .withoutResponse : .withResponse
        remote.writeValue(data, for: tx, type: type)
    }

    private func transcribe() {
        let samples = pcm
        pcm.removeAll(keepingCapacity: true)
        guard samples.count > 1600 else {
            log("too short")
            return
        }
        guard speechReady else {
            log("speech unavailable")
            return
        }
        let recognizer = SFSpeechRecognizer(locale: Locale(identifier: "zh-CN"))
            ?? SFSpeechRecognizer(locale: Locale(identifier: "en-US"))
        guard let recognizer, recognizer.isAvailable else {
            log("speech recognizer unavailable")
            return
        }
        let url = writeWav(samples)
        let request = SFSpeechURLRecognitionRequest(url: url)
        request.shouldReportPartialResults = false
        recognizer.recognitionTask(with: request) { result, error in
            try? FileManager.default.removeItem(at: url)
            if let error {
                self.log("speech error \(error.localizedDescription)")
                return
            }
            guard let result, result.isFinal else { return }
            let text = result.bestTranscription.formattedString.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !text.isEmpty else { return }
            print("TEXT\t\(text)")
            fflush(stdout)
        }
    }

    private func writeWav(_ samples: [Int16]) -> URL {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("rc003-\(UUID().uuidString).wav")
        var data = Data()
        func le32(_ v: UInt32) { var x = v.littleEndian; data.append(Data(bytes: &x, count: 4)) }
        func le16(_ v: UInt16) { var x = v.littleEndian; data.append(Data(bytes: &x, count: 2)) }
        let payload = UInt32(samples.count * 2)
        data.append("RIFF".data(using: .ascii)!)
        le32(36 + payload)
        data.append("WAVEfmt ".data(using: .ascii)!)
        let rate: UInt32 = codec == 0x02 ? 16000 : 8000
        le32(16); le16(1); le16(1); le32(rate); le32(rate * 2); le16(2); le16(16)
        data.append("data".data(using: .ascii)!)
        le32(payload)
        samples.withUnsafeBufferPointer { buf in
            data.append(Data(buffer: buf))
        }
        try! data.write(to: url)
        return url
    }

    private func log(_ message: String) {
        fputs("STATUS\t\(message)\n", stderr)
        fflush(stderr)
    }
}

let bridge = VoiceBridge()
bridge.start()
RunLoop.main.run()
