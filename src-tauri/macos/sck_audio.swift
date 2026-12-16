import CoreMedia
import Darwin
import Foundation
import ScreenCaptureKit

final class StopCoordinator: @unchecked Sendable {
    private let lock = NSLock()
    private let sema = DispatchSemaphore(value: 0)
    private var _stopped = false
    private var _exitCode: Int32 = 0

    var exitCode: Int32 {
        lock.lock()
        defer { lock.unlock() }
        return _exitCode
    }

    func trigger(exitCode code: Int32) {
        lock.lock()
        let alreadyStopped = _stopped
        if !alreadyStopped {
            _stopped = true
            _exitCode = code
        }
        lock.unlock()
        if !alreadyStopped {
            sema.signal()
        }
    }

    func wait() {
        sema.wait()
    }
}

private func writeStderr(_ message: String) {
    if let data = (message + "\n").data(using: .utf8) {
        FileHandle.standardError.write(data)
    }
}

private func isPermissionError(_ error: Error) -> Bool {
    let nsErr = error as NSError
    if nsErr.code == -3801 {
        return true
    }
    let desc = nsErr.localizedDescription.lowercased()
    return desc.contains("declined")
        || desc.contains("permission")
        || desc.contains("tcc")
        || desc.contains("not permitted")
}

private func writeAllStdout(_ ptr: UnsafeRawPointer, count: Int, coordinator: StopCoordinator) -> Bool {
    var offset = 0
    while offset < count {
        let written = Darwin.write(STDOUT_FILENO, ptr.advanced(by: offset), count - offset)
        if written > 0 {
            offset += written
        } else if written < 0 {
            if errno == EINTR {
                continue
            }
            coordinator.trigger(exitCode: 0)
            return false
        } else {
            coordinator.trigger(exitCode: 0)
            return false
        }
    }
    return true
}

@available(macOS 13.0, *)
final class StreamDelegate: NSObject, SCStreamDelegate, @unchecked Sendable {
    private let coordinator: StopCoordinator

    init(coordinator: StopCoordinator) {
        self.coordinator = coordinator
        super.init()
    }

    func stream(_ stream: SCStream, didStopWithError error: Error) {
        if isPermissionError(error) {
            writeStderr("SCK_PERMISSION_DENIED: \(error.localizedDescription)")
            coordinator.trigger(exitCode: 2)
        } else {
            writeStderr("SCK_STREAM_STOPPED: \(error.localizedDescription)")
            coordinator.trigger(exitCode: 3)
        }
    }
}

@available(macOS 13.0, *)
final class AudioOutputHandler: NSObject, SCStreamOutput, @unchecked Sendable {
    private let coordinator: StopCoordinator

    init(coordinator: StopCoordinator) {
        self.coordinator = coordinator
        super.init()
    }

    func stream(
        _ stream: SCStream,
        didOutputSampleBuffer sampleBuffer: CMSampleBuffer,
        of outputType: SCStreamOutputType
    ) {
        guard outputType == .audio else { return }
        guard CMSampleBufferDataIsReady(sampleBuffer) else { return }

        guard let formatDesc = CMSampleBufferGetFormatDescription(sampleBuffer),
              let asbdPtr = CMAudioFormatDescriptionGetStreamBasicDescription(formatDesc)
        else {
            return
        }
        let asbd = asbdPtr.pointee
        let roundedRate = asbd.mSampleRate.rounded()
        guard roundedRate >= 8_000, roundedRate <= 192_000 else { return }
        let sampleRate = UInt32(roundedRate)

        let numFrames = CMSampleBufferGetNumSamples(sampleBuffer)
        guard numFrames > 0 else { return }

        var neededSize = 0
        let sizeStatus = CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(
            sampleBuffer,
            bufferListSizeNeededOut: &neededSize,
            bufferListOut: nil,
            bufferListSize: 0,
            blockBufferAllocator: nil,
            blockBufferMemoryAllocator: nil,
            flags: kCMSampleBufferFlag_AudioBufferList_Assure16ByteAlignment,
            blockBufferOut: nil
        )
        guard sizeStatus == noErr || neededSize > 0, neededSize > 0 else { return }

        let rawListPtr = UnsafeMutableRawPointer.allocate(
            byteCount: neededSize,
            alignment: MemoryLayout<AudioBufferList>.alignment
        )
        defer { rawListPtr.deallocate() }

        var blockBuffer: CMBlockBuffer?
        let audioBufferListPtr = rawListPtr.assumingMemoryBound(to: AudioBufferList.self)
        let status = CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(
            sampleBuffer,
            bufferListSizeNeededOut: nil,
            bufferListOut: audioBufferListPtr,
            bufferListSize: neededSize,
            blockBufferAllocator: nil,
            blockBufferMemoryAllocator: nil,
            flags: kCMSampleBufferFlag_AudioBufferList_Assure16ByteAlignment,
            blockBufferOut: &blockBuffer
        )
        guard status == noErr else { return }

        let buffers = UnsafeMutableAudioBufferListPointer(audioBufferListPtr)
        guard !buffers.isEmpty else { return }

        let isFloat = (asbd.mFormatFlags & kAudioFormatFlagIsFloat) != 0
        let isSignedInt = (asbd.mFormatFlags & kAudioFormatFlagIsSignedInteger) != 0
        let bits = asbd.mBitsPerChannel

        var mono = [Float32](repeating: 0.0, count: numFrames)

        if isFloat && bits == 32 {
            mixBuffersFloat32(buffers: buffers, numFrames: numFrames, into: &mono)
        } else if isSignedInt && bits == 16 {
            mixBuffersInt16(buffers: buffers, numFrames: numFrames, into: &mono)
        } else if isSignedInt && bits == 32 {
            mixBuffersInt32(buffers: buffers, numFrames: numFrames, into: &mono)
        } else {
            return
        }

        // Frame format: "FOLA" (4 bytes) + sampleRate (LE u32) + sampleCount (LE u32) + mono Float32 samples (LE)
        let frameCount = UInt32(mono.count)
        let headerBytes = 12
        let payloadBytes = mono.count * MemoryLayout<Float32>.size
        var packet = Data(count: headerBytes + payloadBytes)
        packet.withUnsafeMutableBytes { rawBuf in
            guard let base = rawBuf.baseAddress else { return }
            base.storeBytes(of: UInt8(0x46), toByteOffset: 0, as: UInt8.self) // 'F'
            base.storeBytes(of: UInt8(0x4F), toByteOffset: 1, as: UInt8.self) // 'O'
            base.storeBytes(of: UInt8(0x4C), toByteOffset: 2, as: UInt8.self) // 'L'
            base.storeBytes(of: UInt8(0x41), toByteOffset: 3, as: UInt8.self) // 'A'
            base.storeBytes(of: sampleRate.littleEndian, toByteOffset: 4, as: UInt32.self)
            base.storeBytes(of: frameCount.littleEndian, toByteOffset: 8, as: UInt32.self)
            mono.withUnsafeBytes { monoRaw in
                if let src = monoRaw.baseAddress {
                    base.advanced(by: headerBytes).copyMemory(from: src, byteCount: payloadBytes)
                }
            }
        }

        packet.withUnsafeBytes { rawBuf in
            if let base = rawBuf.baseAddress {
                _ = writeAllStdout(base, count: rawBuf.count, coordinator: coordinator)
            }
        }
    }

    private func mixBuffersFloat32(
        buffers: UnsafeMutableAudioBufferListPointer,
        numFrames: Int,
        into mono: inout [Float32]
    ) {
        if buffers.count == 1 {
            let buf = buffers[0]
            guard let mData = buf.mData else { return }
            let channels = max(1, Int(buf.mNumberChannels))
            let totalSamples = Int(buf.mDataByteSize) / MemoryLayout<Float32>.size
            let frames = min(numFrames, totalSamples / channels)
            let ptr = mData.assumingMemoryBound(to: Float32.self)
            if channels == 1 {
                for f in 0..<frames {
                    mono[f] = ptr[f]
                }
            } else {
                let inv = 1.0 / Float32(channels)
                for f in 0..<frames {
                    var sum: Float32 = 0.0
                    let base = f * channels
                    for c in 0..<channels {
                        sum += ptr[base + c]
                    }
                    mono[f] = sum * inv
                }
            }
        } else {
            var totalChannels = 0
            for buf in buffers where buf.mData != nil {
                totalChannels += max(1, Int(buf.mNumberChannels))
            }
            guard totalChannels > 0 else { return }
            let inv = 1.0 / Float32(totalChannels)
            for buf in buffers {
                guard let mData = buf.mData else { continue }
                let channels = max(1, Int(buf.mNumberChannels))
                let totalSamples = Int(buf.mDataByteSize) / MemoryLayout<Float32>.size
                let frames = min(numFrames, totalSamples / channels)
                let ptr = mData.assumingMemoryBound(to: Float32.self)
                if channels == 1 {
                    for f in 0..<frames {
                        mono[f] += ptr[f] * inv
                    }
                } else {
                    for f in 0..<frames {
                        let base = f * channels
                        for c in 0..<channels {
                            mono[f] += ptr[base + c] * inv
                        }
                    }
                }
            }
        }
    }

    private func mixBuffersInt16(
        buffers: UnsafeMutableAudioBufferListPointer,
        numFrames: Int,
        into mono: inout [Float32]
    ) {
        let scale: Float32 = 1.0 / 32768.0
        var totalChannels = 0
        for buf in buffers where buf.mData != nil {
            totalChannels += max(1, Int(buf.mNumberChannels))
        }
        guard totalChannels > 0 else { return }
        let inv = scale / Float32(totalChannels)
        for buf in buffers {
            guard let mData = buf.mData else { continue }
            let channels = max(1, Int(buf.mNumberChannels))
            let totalSamples = Int(buf.mDataByteSize) / MemoryLayout<Int16>.size
            let frames = min(numFrames, totalSamples / channels)
            let ptr = mData.assumingMemoryBound(to: Int16.self)
            for f in 0..<frames {
                let base = f * channels
                for c in 0..<channels {
                    mono[f] += Float32(ptr[base + c]) * inv
                }
            }
        }
    }

    private func mixBuffersInt32(
        buffers: UnsafeMutableAudioBufferListPointer,
        numFrames: Int,
        into mono: inout [Float32]
    ) {
        let scale: Float32 = 1.0 / 2147483648.0
        var totalChannels = 0
        for buf in buffers where buf.mData != nil {
            totalChannels += max(1, Int(buf.mNumberChannels))
        }
        guard totalChannels > 0 else { return }
        let inv = scale / Float32(totalChannels)
        for buf in buffers {
            guard let mData = buf.mData else { continue }
            let channels = max(1, Int(buf.mNumberChannels))
            let totalSamples = Int(buf.mDataByteSize) / MemoryLayout<Int32>.size
            let frames = min(numFrames, totalSamples / channels)
            let ptr = mData.assumingMemoryBound(to: Int32.self)
            for f in 0..<frames {
                let base = f * channels
                for c in 0..<channels {
                    mono[f] += Float32(ptr[base + c]) * inv
                }
            }
        }
    }
}

@available(macOS 13.0, *)
func runCapture() async {
    let coordinator = StopCoordinator()
    let sigQueue = DispatchQueue.global(qos: .userInitiated)

    Darwin.signal(SIGTERM, SIG_IGN)
    Darwin.signal(SIGINT, SIG_IGN)

    let termSrc = DispatchSource.makeSignalSource(signal: SIGTERM, queue: sigQueue)
    let intSrc = DispatchSource.makeSignalSource(signal: SIGINT, queue: sigQueue)
    let signalHandler: @Sendable () -> Void = {
        coordinator.trigger(exitCode: 0)
    }
    termSrc.setEventHandler(handler: signalHandler)
    intSrc.setEventHandler(handler: signalHandler)
    termSrc.resume()
    intSrc.resume()

    let content: SCShareableContent
    do {
        content = try await SCShareableContent.excludingDesktopWindows(
            false,
            onScreenWindowsOnly: true
        )
    } catch {
        termSrc.cancel()
        intSrc.cancel()
        if isPermissionError(error) {
            writeStderr("SCK_PERMISSION_DENIED: \(error.localizedDescription)")
            Darwin.exit(2)
        } else {
            writeStderr("SCK_ERROR: \(error.localizedDescription)")
            Darwin.exit(1)
        }
    }

    guard let display = content.displays.first else {
        termSrc.cancel()
        intSrc.cancel()
        writeStderr("SCK_ERROR: No display found for ScreenCaptureKit audio capture")
        Darwin.exit(1)
    }

    let filter = SCContentFilter(display: display, excludingWindows: [])
    let config = SCStreamConfiguration()
    config.capturesAudio = true
    config.excludesCurrentProcessAudio = true
    config.sampleRate = 48_000
    config.channelCount = 2
    config.width = 2
    config.height = 2
    config.showsCursor = false
    config.minimumFrameInterval = CMTime(value: 10, timescale: 1)

    let delegate = StreamDelegate(coordinator: coordinator)
    let handler = AudioOutputHandler(coordinator: coordinator)
    let stream = SCStream(filter: filter, configuration: config, delegate: delegate)
    let audioQueue = DispatchQueue(label: "com.folio.sck.audio")

    do {
        try stream.addStreamOutput(handler, type: .audio, sampleHandlerQueue: audioQueue)
        try await stream.startCapture()
    } catch {
        termSrc.cancel()
        intSrc.cancel()
        if isPermissionError(error) {
            writeStderr("SCK_PERMISSION_DENIED: \(error.localizedDescription)")
            Darwin.exit(2)
        } else {
            writeStderr("SCK_ERROR: \(error.localizedDescription)")
            Darwin.exit(1)
        }
    }

    await withCheckedContinuation { (cont: CheckedContinuation<Void, Never>) in
        DispatchQueue.global(qos: .userInitiated).async {
            coordinator.wait()
            cont.resume()
        }
    }

    termSrc.cancel()
    intSrc.cancel()
    try? await stream.stopCapture()

    withExtendedLifetime((handler, delegate, stream, termSrc, intSrc)) {}
    Darwin.exit(coordinator.exitCode)
}

Darwin.signal(SIGPIPE, SIG_IGN)

if #available(macOS 13.0, *) {
    let done = DispatchSemaphore(value: 0)
    Task {
        await runCapture()
        done.signal()
    }
    done.wait()
} else {
    writeStderr("SCK_ERROR: macOS 13.0 or later is required for ScreenCaptureKit system audio capture")
    Darwin.exit(1)
}
