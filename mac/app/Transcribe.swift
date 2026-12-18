import AVFoundation
import Foundation
import Speech

// One completed, authenticated ADV utterance. stdin and stdout are private pipes.
// No system microphone, disk recording, asset downloads or network fallback.
@main
struct Transcribe {
    static let limit = 16_000 * 2 * 300
    static func main() async {
        guard #available(macOS 26.0, *), CommandLine.arguments.count == 2,
              SpeechTranscriber.isAvailable else { exit(1) }
        do {
            try await run(CommandLine.arguments[1])
        } catch {
            exit(1)
        }
    }

    @available(macOS 26.0, *)
    static func run(_ option: String) async throws {
        let installed = await SpeechTranscriber.installedLocales
        let supported = ["zh_CN", "zh_TW", "en_US", "en_GB"].filter { key in
            installed.contains { $0.identifier == key }
        }
        if option == "--list" {
            FileHandle.standardOutput.write(try JSONEncoder().encode(supported))
            return
        }
        guard supported.contains(option),
              let format = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 16000,
                                         channels: 1, interleaved: false) else { exit(1) }
        let transcriber = SpeechTranscriber(locale: Locale(identifier: option), preset: .transcription)
        let analyzer = SpeechAnalyzer(modules: [transcriber])
        let results = Task {
            var text = ""
            for try await result in transcriber.results where result.isFinal {
                text += String(result.text.characters)
            }
            return text.trimmingCharacters(in: .whitespacesAndNewlines)
        }
        let (input, writer) = AsyncStream<AnalyzerInput>.makeStream()
        var total = 0
        var pending: UInt8?
        while true {
            var data = FileHandle.standardInput.readData(ofLength: 32000)
            if data.isEmpty { break }
            total += data.count
            if let pending { data.insert(pending, at: data.startIndex) }
            pending = data.count.isMultiple(of: 2) ? nil : data.removeLast()
            if data.isEmpty { continue }
            let count = AVAudioFrameCount(data.count / 2)
            guard total <= limit, data.count.isMultiple(of: 2),
                  let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: count),
                  let channel = buffer.int16ChannelData?[0] else { exit(1) }
            buffer.frameLength = count
            data.withUnsafeBytes { bytes in
                if let start = bytes.baseAddress { memcpy(channel, start, data.count) }
            }
            writer.yield(AnalyzerInput(buffer: buffer))
        }
        writer.finish()
        guard pending == nil, total > 0 else { exit(1) }
        guard let last = try await analyzer.analyzeSequence(input) else { exit(1) }
        try await analyzer.finalizeAndFinish(through: last)
        let text = try await results.value
        FileHandle.standardOutput.write(Data(text.utf8))
    }
}
