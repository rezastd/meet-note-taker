import CoreMedia
import Foundation
import ScreenCaptureKit

@available(macOS 13.0, *)
final class AudioOutputHandler: NSObject, SCStreamOutput {
    private let stdout = FileHandle.standardOutput

    func stream(
        _ stream: SCStream,
        didOutputSampleBuffer sampleBuffer: CMSampleBuffer,
        of outputType: SCStreamOutputType
    ) {
        guard outputType == .audio else { return }
        guard CMSampleBufferDataIsReady(sampleBuffer) else { return }

        var blockBuffer: CMBlockBuffer?
        let listSize = MemoryLayout<AudioBufferList>.size + MemoryLayout<AudioBuffer>.size * 2
        let rawListPtr = UnsafeMutableRawPointer.allocate(
            byteCount: listSize,
            alignment: MemoryLayout<AudioBufferList>.alignment
        )
        defer { rawListPtr.deallocate() }

        let audioBufferListPtr = rawListPtr.assumingMemoryBound(to: AudioBufferList.self)
        let status = CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(
            sampleBuffer,
            bufferListSizeNeededOut: nil,
            bufferListOut: audioBufferListPtr,
            bufferListSize: listSize,
            blockBufferAllocator: nil,
            blockBufferMemoryAllocator: nil,
            flags: kCMSampleBufferFlag_AudioBufferList_Assure16ByteAlignment,
            blockBufferOut: &blockBuffer
        )

        guard status == noErr else { return }
        let buffers = UnsafeMutableAudioBufferListPointer(audioBufferListPtr)
        guard let first = buffers.first, let firstData = first.mData else { return }

        let sampleCount = Int(first.mDataByteSize) / MemoryLayout<Float32>.size
        if sampleCount <= 0 { return }

        if buffers.count == 1 && first.mNumberChannels == 1 {
            let data = Data(bytes: firstData, count: sampleCount * MemoryLayout<Float32>.size)
            stdout.write(data)
            return
        }

        // Mix down to mono Float32
        var mono = [Float32](repeating: 0.0, count: sampleCount)
        if buffers.count == 1 && first.mNumberChannels > 1 {
            let channels = Int(first.mNumberChannels)
            let frames = sampleCount / channels
            mono = [Float32](repeating: 0.0, count: frames)
            let ptr = firstData.assumingMemoryBound(to: Float32.self)
            let inv = 1.0 / Float32(channels)
            for f in 0..<frames {
                var sum: Float32 = 0
                for c in 0..<channels {
                    sum += ptr[f * channels + c]
                }
                mono[f] = sum * inv
            }
        } else {
            let inv = 1.0 / Float32(buffers.count)
            for buf in buffers {
                guard let mData = buf.mData else { continue }
                let count = min(sampleCount, Int(buf.mDataByteSize) / MemoryLayout<Float32>.size)
                let ptr = mData.assumingMemoryBound(to: Float32.self)
                for i in 0..<count {
                    mono[i] += ptr[i] * inv
                }
            }
        }

        mono.withUnsafeBytes { rawBytes in
            if let base = rawBytes.baseAddress {
                stdout.write(Data(bytes: base, count: rawBytes.count))
            }
        }
    }
}

@available(macOS 13.0, *)
func runCapture() async throws {
    let content = try await SCShareableContent.excludingDesktopWindows(
        false,
        onScreenWindowsOnly: true
    )
    guard let display = content.displays.first else {
        fputs("No display found for ScreenCaptureKit audio capture\n", stderr)
        exit(1)
    }

    let filter = SCContentFilter(display: display, excludingWindows: [])
    let config = SCStreamConfiguration()
    config.capturesAudio = true
    config.excludesCurrentProcessAudio = true
    config.sampleRate = 16_000
    config.channelCount = 1
    config.width = 2
    config.height = 2
    config.minimumFrameInterval = CMTime(value: 1, timescale: 1)

    let handler = AudioOutputHandler()
    let stream = SCStream(filter: filter, configuration: config, delegate: nil)
    let queue = DispatchQueue(label: "com.folio.sck.audio")
    try stream.addStreamOutput(handler, type: .audio, sampleHandlerQueue: queue)
    try await stream.startCapture()

    let stopGroup = DispatchGroup()
    stopGroup.enter()

    signal(SIGTERM, SIG_IGN)
    signal(SIGINT, SIG_IGN)
    let termSrc = DispatchSource.makeSignalSource(signal: SIGTERM, queue: .main)
    let intSrc = DispatchSource.makeSignalSource(signal: SIGINT, queue: .main)
    let finish = {
        Task {
            try? await stream.stopCapture()
            stopGroup.leave()
        }
    }
    termSrc.setEventHandler(handler: finish)
    intSrc.setEventHandler(handler: finish)
    termSrc.resume()
    intSrc.resume()

    await withCheckedContinuation { (cont: CheckedContinuation<Void, Never>) in
        stopGroup.notify(queue: .global()) {
            cont.resume()
        }
    }
}

if #available(macOS 13.0, *) {
    let sema = DispatchSemaphore(value: 0)
    Task {
        do {
            try await runCapture()
        } catch {
            fputs("ScreenCaptureKit error: \(error)\n", stderr)
            exit(1)
        }
        sema.signal()
    }
    sema.wait()
} else {
    fputs("macOS 13.0 or later is required for ScreenCaptureKit system audio capture\n", stderr)
    exit(1)
}
