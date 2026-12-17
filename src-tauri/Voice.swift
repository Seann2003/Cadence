import AVFoundation
import Speech

typealias NotifyVoice = @convention(c) (UInt32, Int32, UnsafePointer<CChar>) -> Void

// All state changes run on the main queue. The audio tap only feeds the
// on-device recognizer. No audio files or network fallback.
private final class Recording {
    static var current: Recording?
    let id: UInt32
    let notify: NotifyVoice
    let engine = AVAudioEngine()
    let request = SFSpeechAudioBufferRecognitionRequest()
    var recognizer: SFSpeechRecognizer?
    var task: SFSpeechRecognitionTask?
    var listening = false
    var finishing = false
    var transcript = ""

    init(_ id: UInt32, _ notify: @escaping NotifyVoice) {
        self.id = id
        self.notify = notify
    }

    func begin() {
        guard Bundle.main.object(forInfoDictionaryKey: "NSMicrophoneUsageDescription") != nil,
              Bundle.main.object(forInfoDictionaryKey: "NSSpeechRecognitionUsageDescription") != nil else {
            return end("Open the packaged Cadence app to record a prompt.")
        }
        AVCaptureDevice.requestAccess(for: .audio) { [weak self] allowed in
            DispatchQueue.main.async {
                guard let self, Recording.current === self else { return }
                guard allowed else { return self.end("Enable Microphone access for Cadence in System Settings → Privacy & Security.") }
                SFSpeechRecognizer.requestAuthorization { [weak self] status in
                    DispatchQueue.main.async {
                        guard let self, Recording.current === self else { return }
                        guard status == .authorized else { return self.end("Enable Speech Recognition for Cadence in System Settings → Privacy & Security.") }
                        self.listen()
                    }
                }
            }
        }
    }

    func listen() {
        guard let speech = SFSpeechRecognizer(), speech.supportsOnDeviceRecognition, speech.isAvailable else {
            return end("On-device speech recognition is unavailable for the current language. Try macOS Dictation.")
        }
        recognizer = speech
        request.requiresOnDeviceRecognition = true
        request.shouldReportPartialResults = true
        request.addsPunctuation = true
        let input = engine.inputNode
        let format = input.outputFormat(forBus: 0)
        guard format.sampleRate > 0 && format.channelCount > 0 else { return end("No microphone is available.") }
        input.installTap(onBus: 0, bufferSize: 1024, format: format) { [request] buffer, _ in
            request.append(buffer)
        }
        listening = true
        task = speech.recognitionTask(with: request) { [weak self] result, error in
            DispatchQueue.main.async {
                guard let self, Recording.current === self else { return }
                if let result {
                    self.transcript = result.bestTranscription.formattedString
                    if result.isFinal { return self.end() }
                    self.notify(self.id, 1, self.transcript)
                }
                if error != nil { self.end(self.transcript.isEmpty ? "No speech recognized. Check your microphone and try again." : nil) }
            }
        }
        do {
            engine.prepare()
            try engine.start()
        } catch { return end("Could not start this microphone. Check your input device.") }
        notify(id, 1, "")
        DispatchQueue.main.asyncAfter(deadline: .now() + 60) { [weak self] in self?.finish() }
    }

    func stopAudio() {
        guard listening else { return }
        listening = false
        engine.stop()
        engine.inputNode.removeTap(onBus: 0)
        request.endAudio()
    }

    func finish() {
        guard Recording.current === self, !finishing else { return }
        finishing = true
        stopAudio()
        notify(id, 2, transcript)
        DispatchQueue.main.asyncAfter(deadline: .now() + 3) { [weak self] in self?.end() }
    }

    func end(_ error: String? = nil, discard: Bool = false) {
        guard Recording.current === self else { return }
        Recording.current = nil
        stopAudio()
        task?.cancel()
        task = nil
        if discard { notify(id, 4, "") }
        else if let error { notify(id, 4, error) }
        else if transcript.isEmpty { notify(id, 4, "No speech recognized. Try again.") }
        else { notify(id, 3, transcript) }
    }
}

@_cdecl("cadence_record")
func record(_ id: UInt32, _ notify: @escaping NotifyVoice) {
    DispatchQueue.main.async {
        Recording.current?.end(discard: true)
        let session = Recording(id, notify)
        Recording.current = session
        session.begin()
    }
}

@_cdecl("cadence_finish")
func finish(_ id: UInt32, _ discard: Bool) {
    DispatchQueue.main.async {
        guard let session = Recording.current, session.id == id else { return }
        if discard { session.end(discard: true) } else { session.finish() }
    }
}
