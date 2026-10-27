import CrampetDevice
import CrampetPrimitives
import Foundation
import ImageIO

/// Serves recorded JPEG frames as `Engine.screenFrames` would (D61), for previews and tests: the
/// files of a folder in name order, once or round and round, each `1 / rate` seconds after the
/// last. Any session id is served the same frames.
public struct FrameReplay: DeviceStreaming {
  private let folder: URL
  private let rate: Double
  private let loops: Bool

  /// - Parameters:
  ///   - folder: holds the frames as `*.jpg`.
  ///   - rate: frames a second.
  ///   - loops: whether to go back to the first frame after the last, else the stream ends.
  public init(folder: URL, rate: Double = 8, loops: Bool = true) {
    self.folder = folder
    self.rate = rate
    self.loops = loops
  }

  #if DEBUG
    /// The frames at `packages/ui/Fixtures/sessions/<name>/frames/`, found from this checkout's
    /// sources.
    public static func fixture(_ name: String, rate: Double = 8, loops: Bool = true) -> Self {
      Self(
        folder: SessionReplay.fixtureFolder(name).appending(
          path: "frames", directoryHint: .isDirectory),
        rate: rate, loops: loops)
    }
  #endif

  public func frames(of session: SessionID, scale: Double) async throws
    -> any (AsyncSequence<DeviceFrame, any Error> & Sendable)
  {
    let files = try FileManager.default.contentsOfDirectory(
      at: folder, includingPropertiesForKeys: nil
    )
    .filter { $0.pathExtension == "jpg" }
    .sorted { $0.lastPathComponent < $1.lastPathComponent }
    let recorded = try files.map { try Self.frame(at: $0) }
    let (stream, continuation) = AsyncThrowingStream.makeStream(
      of: DeviceFrame.self, throwing: (any Error).self)
    guard !recorded.isEmpty else {
      continuation.finish()
      return stream
    }
    let period = Duration.seconds(1 / rate)
    // Pacing outlives this call: the caller reads the stream, and cancelling it stops the task.
    let task = Task {
      repeat {
        for frame in recorded {
          do { try await Task.sleep(for: period) } catch { return }
          let now = DeviceFrame(jpeg: frame.jpeg, size: frame.size, capturedAt: Date())
          if case .terminated = continuation.yield(now) { return }
        }
      } while loops
      continuation.finish()
    }
    continuation.onTermination = { _ in task.cancel() }
    return stream
  }

  private static func frame(at file: URL) throws -> DeviceFrame {
    let jpeg = try Data(contentsOf: file)
    guard let source = CGImageSourceCreateWithData(jpeg as CFData, nil),
      let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
      let width = properties[kCGImagePropertyPixelWidth] as? Double,
      let height = properties[kCGImagePropertyPixelHeight] as? Double
    else {
      throw CrampetError(
        code: .storageFailed, message: "\(file.lastPathComponent) isn't a readable JPEG")
    }
    return DeviceFrame(jpeg: jpeg, size: Size(width: width, height: height), capturedAt: Date())
  }
}
