import CrampetPrimitives
import CrampetProjects
import Foundation

/// A project's local secrets, `.crampet/secrets.env` (D39): `NAME=value` lines in dotenv syntax
/// (see `Contents`), never committed. Crampet writes the file owner-only and keeps it in
/// `.crampet/.gitignore`. It's read afresh on every lookup, so an edit applies to the next run.
///
/// Holds no values, only where the file is.
public struct SecretsFile: SecretProvider, Sendable {
  public static let fileName = "secrets.env"

  /// `.crampet/secrets.env`. It may not exist: then it has no secrets.
  public let url: URL

  /// - Parameter directory: the project's `.crampet` folder.
  public init(directory: URL) {
    url = directory.appending(path: Self.fileName)
  }

  public func secret(_ name: String) async throws -> String {
    guard let value = try value(name) else {
      throw CrampetError(
        code: .secretNotFound, message: "No secret \(name) in .crampet/\(Self.fileName)",
        hint: "Add \(name)=… to \(url.path(percentEncoded: false))")
    }
    return value
  }

  /// The names the file has secrets for, never their values.
  public func names() throws -> [String] {
    try contents().values.filter { !$0.value.isEmpty }.keys.sorted()
  }

  /// Adds the secrets of the dotenv file at `source`, replacing those with the same names. A name
  /// may carry the `CRAMPET_SECRET_` prefix, so the file CI's environment is made from imports as
  /// it is.
  ///
  /// Writes the file owner-only (0600), and adds it to `.crampet/.gitignore` if it isn't there.
  ///
  /// - Returns: the names imported.
  /// - Throws: `CONFIG_INVALID` when either file isn't dotenv.
  @discardableResult
  public func importSecrets(from source: URL) throws -> [String] {
    let prefix = EnvSecretProvider.prefix
    var secrets: [String: String] = [:]
    for (name, value) in try Contents(Self.read(source) ?? "", source: source.lastPathComponent)
      .values
    {
      secrets[name.hasPrefix(prefix) ? String(name.dropFirst(prefix.count)) : name] = value
    }
    let imported = secrets.sorted { $0.key < $1.key }.map { (name: $0.key, value: $0.value) }
    try write(contents().text(setting: imported))
    return imported.map(\.name)
  }

  func value(_ name: String) throws -> String? {
    guard let value = try contents().values[name], !value.isEmpty else { return nil }
    return value
  }

  private func contents() throws -> Contents {
    try Contents(Self.read(url) ?? "", source: ".crampet/\(Self.fileName)")
  }

  /// The text of the file at `url`; `nil` when there's none.
  private static func read(_ url: URL) throws -> String? {
    guard FileManager.default.fileExists(atPath: url.path(percentEncoded: false)) else {
      return nil
    }
    do {
      return try String(contentsOf: url, encoding: .utf8)
    } catch {
      throw CrampetError(
        code: .internal,
        message: "Couldn't read \(url.path(percentEncoded: false)): \(error.localizedDescription)")
    }
  }

  /// Replaces the file with `text`, atomically and owner-only from the start, after making sure
  /// git ignores it.
  private func write(_ text: String) throws {
    let directory = url.deletingLastPathComponent()
    let manager = FileManager.default
    let temporary = directory.appending(path: ".\(Self.fileName).\(UUID().uuidString)")
    do {
      try manager.createDirectory(at: directory, withIntermediateDirectories: true)
      try ignore(in: directory)
      guard
        manager.createFile(
          atPath: temporary.path(percentEncoded: false), contents: Data(text.utf8),
          attributes: [.posixPermissions: 0o600])
      else {
        throw CocoaError(.fileWriteUnknown)
      }
      // `rename` keeps the new file's permissions, where `replaceItemAt` keeps the old one's.
      guard
        rename(temporary.path(percentEncoded: false), url.path(percentEncoded: false)) == 0
      else {
        throw CocoaError(.fileWriteUnknown)
      }
    } catch {
      try? manager.removeItem(at: temporary)
      throw CrampetError(
        code: .internal,
        message: "Couldn't write \(url.path(percentEncoded: false)): \(error.localizedDescription)")
    }
  }

  /// Adds the file to `.crampet/.gitignore`, creating it with the documented `local/` too.
  private func ignore(in directory: URL) throws {
    let gitignore = directory.appending(path: ".gitignore")
    let text = try Self.read(gitignore)
    let lines = text?.split(whereSeparator: \.isNewline).map {
      $0.trimmingCharacters(in: .whitespaces)
    }
    if let lines, lines.contains(Self.fileName) || lines.contains("/\(Self.fileName)") { return }
    let updated =
      if let text {
        text + (text.isEmpty || text.hasSuffix("\n") ? "" : "\n") + "\(Self.fileName)\n"
      } else {
        "local/\n\(Self.fileName)\n"
      }
    try Data(updated.utf8).write(to: gitignore, options: .atomic)
  }
}

extension SecretsFile: CustomStringConvertible {
  public var description: String { "SecretsFile(\(url.path(percentEncoded: false)))" }
}
