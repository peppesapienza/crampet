import CrampetPrimitives

extension ProjectConfig {
  /// The environment `crampet run --env <name>` selects (D41). Only an environment declared in
  /// `crampet.yaml` can be selected; its values are in the gitignored `.crampet/env/<name>.env`
  /// or the pipeline's env vars (D40). A run without `--env` has no environment.
  ///
  /// - Throws: `INVALID_ARGS` when `crampet.yaml` doesn't declare `name`, listing those it does.
  public func environment(named name: String) throws -> Environment {
    guard let environment = environments[name] else {
      let declared = environments.keys.sorted()
      throw CrampetError(
        code: .invalidArguments, message: "No environment `\(name)` in crampet.yaml",
        hint: declared.isEmpty
          ? "Declare it under `environments:`, e.g. `\(name): { secrets: [] }`"
          : "Use one of: \(declared.joined(separator: ", "))")
    }
    return environment
  }
}

extension String {
  /// Letters, digits, `-` and `_`: an environment's name is a file name (`env/<name>.env`) and a
  /// `--env` argument as it is.
  var isEnvironmentName: Bool {
    !isEmpty && allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber || "-_".contains($0)) }
  }
}

extension String {
  /// `[A-Za-z_][A-Za-z0-9_]*`, as in `${vars.NAME}` and `${secrets.NAME}`.
  public var isVariableName: Bool {
    guard let first, first == "_" || (first.isASCII && first.isLetter) else { return false }
    return allSatisfy { $0 == "_" || ($0.isASCII && ($0.isLetter || $0.isNumber)) }
  }
}

extension [String] {
  /// The first name that appears a second time.
  var firstDuplicateName: String? {
    var seen = Set<String>()
    return first { !seen.insert($0).inserted }
  }
}
