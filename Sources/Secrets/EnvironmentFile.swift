import CrampetPrimitives
import CrampetProjects
import Foundation

/// An environment's local values, `.crampet/env/<name>.env` (D40): dotenv `NAME=value` lines
/// (see `Contents`) named as the env vars a pipeline sets. `TEST_USER_EMAIL=…` gives
/// `${vars.TEST_USER_EMAIL}`; `SECRET_TEST_USER_PASSWORD=…` gives
/// `${secrets.TEST_USER_PASSWORD}`.
///
/// - Never committed: Crampet writes it owner-only and keeps `env/*.env` in `.crampet/.gitignore`.
/// - Every entry must be one the environment declares in `crampet.yaml`, under `vars:` or
///   `secrets:`, so a typo is an error rather than a value nobody reads.
/// - Read afresh on every lookup, so an edit applies to the next run.
///
/// Holds no values, only where the file is and what it may hold.
public struct EnvironmentFile: Sendable {
  /// What marks an entry, or an env var, as a secret: `SECRET_<NAME>` holds `${secrets.NAME}`.
  public static let secretPrefix = "SECRET_"

  /// The environment's name.
  public let name: String
  /// `.crampet/env/<name>.env`. It may not exist: then it has no values.
  public let url: URL
  /// The names the file may hold.
  public let declaration: ProjectConfig.Environment

  /// - Parameters:
  ///   - directory: The project's `.crampet` folder.
  ///   - name: An environment `crampet.yaml` declares, as `declaration`.
  public init(directory: URL, environment name: String, declaration: ProjectConfig.Environment) {
    self.name = name
    url = directory.appending(path: Self.path(of: name))
    self.declaration = declaration
  }

  /// Where the file of the environment `name` is, under `.crampet/`: `env/<name>.env`.
  public static func path(of name: String) -> String { "env/\(name).env" }

  /// The value of every variable the file sets.
  ///
  /// - Throws: `CONFIG_INVALID` when the file isn't dotenv or holds a name the environment
  ///   doesn't declare.
  public func variables() throws -> [String: String] {
    try contents().set.filter { !$0.key.hasPrefix(Self.secretPrefix) }
  }

  /// The names of the variables and the secrets the file sets, never their values.
  public func names() throws -> (variables: [String], secrets: [String]) {
    let names = try contents().set.keys.sorted()
    return (
      names.filter { !$0.hasPrefix(Self.secretPrefix) },
      names.filter { $0.hasPrefix(Self.secretPrefix) }.map(\.droppingSecretPrefix)
    )
  }

  /// The secret `name`'s value, when the file sets it.
  func secret(_ name: String) throws -> String? {
    try contents().set[Self.secretPrefix + name]
  }

  /// Adds the entries of the dotenv file at `source` (a pipeline's env file, a teammate's copy),
  /// replacing those with the same names. An empty value is unset: it's skipped, and doesn't
  /// replace a value already here.
  ///
  /// Writes the file owner-only (0600), and adds `env/*.env` to `.crampet/.gitignore` if it isn't
  /// there.
  ///
  /// - Returns: The names imported, as the file writes them (`SECRET_` for a secret).
  /// - Throws: `INVALID_ARGS` when there's no file at `source`; `CONFIG_INVALID` when either file
  ///   isn't dotenv or holds a name the environment doesn't declare. Then nothing is imported.
  @discardableResult
  public func importValues(from source: URL) throws -> [String] {
    guard let text = try Self.read(source) else {
      throw CrampetError(
        code: .invalidArguments, message: "No file at \(source.path(percentEncoded: false))")
    }
    let imported = try contents(text, source: source.lastPathComponent).set
      .sorted { $0.key < $1.key }.map { (name: $0.key, value: $0.value) }
    try write(contents().text(setting: imported))
    return imported.map(\.name)
  }

  private func contents() throws -> Contents {
    try contents(Self.read(url) ?? "", source: ".crampet/\(Self.path(of: name))")
  }

  /// `text` as dotenv, with every entry one the environment declares.
  private func contents(_ text: String, source: String) throws -> Contents {
    let contents = try Contents(text, source: source)
    for entry in contents.entries {
      let isSecret = entry.name.hasPrefix(Self.secretPrefix)
      let declared = isSecret ? declaration.secrets : declaration.vars
      let name = entry.name.droppingSecretPrefix
      guard !declared.contains(name) else { continue }
      let list = isSecret ? "secrets" : "vars"
      throw CrampetError(
        code: .configInvalid,
        message: """
          \(source):\(entry.line + 1): \(entry.name) isn't one of `\(self.name)`'s \(list) in \
          crampet.yaml
          """,
        hint: "Add \(name) to `environments.\(self.name).\(list)`, or remove the line")
    }
    return contents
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
    let folder = url.deletingLastPathComponent()
    let manager = FileManager.default
    let temporary = folder.appending(path: ".\(url.lastPathComponent).\(UUID().uuidString)")
    do {
      try manager.createDirectory(at: folder, withIntermediateDirectories: true)
      try Self.ignore(in: folder.deletingLastPathComponent())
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
    } catch let error as CrampetError {
      try? manager.removeItem(at: temporary)
      throw error
    } catch {
      try? manager.removeItem(at: temporary)
      throw CrampetError(
        code: .internal,
        message: "Couldn't write \(url.path(percentEncoded: false)): \(error.localizedDescription)")
    }
  }

  /// The `.gitignore` line that keeps every environment's file out of git.
  static let ignored = "env/*.env"

  /// Adds `env/*.env` to `.crampet/.gitignore`, creating it with the documented `local/` too.
  /// `crampet init` calls it too, so a project's environment files are ignored from the start.
  ///
  /// - Parameter directory: The project's `.crampet` folder.
  /// - Throws: `INTERNAL` when `.gitignore` can't be read or written.
  public static func ignore(in directory: URL) throws {
    let gitignore = directory.appending(path: ".gitignore")
    let text = try read(gitignore)
    let lines = text?.split(whereSeparator: \.isNewline).map {
      $0.trimmingCharacters(in: .whitespaces)
    }
    if let lines, lines.contains(ignored) || lines.contains("/\(ignored)") { return }
    let updated =
      if let text {
        text + (text.isEmpty || text.hasSuffix("\n") ? "" : "\n") + "\(ignored)\n"
      } else {
        "local/\n\(ignored)\n"
      }
    do {
      try Data(updated.utf8).write(to: gitignore, options: .atomic)
    } catch {
      throw CrampetError(
        code: .internal,
        message:
          "Couldn't write \(gitignore.path(percentEncoded: false)): \(error.localizedDescription)")
    }
  }
}

extension EnvironmentFile: CustomStringConvertible {
  public var description: String { "EnvironmentFile(\(url.path(percentEncoded: false)))" }
}

extension String {
  /// The name a `SECRET_<NAME>` entry or env var is for; the string itself without the prefix.
  var droppingSecretPrefix: String {
    hasPrefix(EnvironmentFile.secretPrefix)
      ? String(dropFirst(EnvironmentFile.secretPrefix.count)) : self
  }
}
