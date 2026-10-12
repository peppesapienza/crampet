/// The language and region a device runs in, as a locale identifier: `en_US`, `de_DE`, `pt_BR`.
/// The OS's own prompts and the app both follow it. Every run pins it (default `en_US`, D29), so
/// text on screen, and with it selectors and interruption titles, doesn't depend on whatever the
/// device or the host happens to be set to. On iOS a change takes a reboot.
public struct DeviceLocale: RawRepresentable, Hashable, Codable, Sendable, CustomStringConvertible {
  public let rawValue: String

  /// `nil` unless `rawValue` is a language code (two or three lowercase letters), optionally
  /// followed by `_` and a script or region (`zh_Hans_CN`, `es_419`). `-` is read as `_`, so
  /// `de-DE` is `de_DE`.
  public init?(rawValue: String) {
    let identifier = rawValue.replacing("-", with: "_")
    let parts = identifier.split(separator: "_", omittingEmptySubsequences: false)
    guard let language = parts.first, (2...3).contains(language.count),
      language.allSatisfy({ $0.isASCII && $0.isLowercase }),
      parts.dropFirst().allSatisfy({
        !$0.isEmpty && $0.allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber) }
      })
    else { return nil }
    self.rawValue = identifier
  }

  /// US English: Crampet's default.
  public static let standard = DeviceLocale(rawValue: "en_US")!

  /// The language as a BCP 47 tag, for the device's language list: `en-US`.
  public var languageTag: String { rawValue.replacing("_", with: "-") }

  public var description: String { rawValue }
}
