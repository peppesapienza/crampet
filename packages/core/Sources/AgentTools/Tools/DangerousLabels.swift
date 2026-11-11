import CrampetDevice
import CrampetPrimitives
import Foundation
import Synchronization

/// The project's `dangerousLabels` (`crampet.yaml`): the tool layer refuses to tap, long-press or
/// answer an alert with them until the user confirms (docs/06-agents.md §2). A label matches an
/// element's label or text, or those of anything inside it, or an alert's button, as a whole,
/// ignoring case, accents and how spaces are written, since `crampet.yaml` writes them as the app
/// shows them.
public final class DangerousLabels: Sendable {
  /// By folded form, as `crampet.yaml` writes them: a refusal quotes these, never the app's text,
  /// which stays inside the untrusted screen.
  private let labels: [String: String]
  /// Folded labels the user allowed, each for one action.
  private let confirmed = Mutex<Set<String>>([])
  /// Labels refused since the host last took them, as `crampet.yaml` writes them.
  private let refused = Mutex<Set<String>>([])

  public init(_ labels: [String] = []) {
    self.labels = Dictionary(
      labels.map { ($0.folded, $0.trimmingCharacters(in: .whitespacesAndNewlines)) },
      uniquingKeysWith: { first, _ in first })
  }

  /// Lets the next action on `label` through, once: what the host calls when the user says yes to
  /// the agent's `ask_user`.
  public func confirm(_ label: String) {
    confirmed.withLock { _ = $0.insert(label.folded) }
  }

  /// The labels refused since the last call, sorted, and forgets them: what the host asks the user
  /// to confirm when the agent's turn ends on a question about them.
  public func takeRefused() -> [String] {
    refused.withLock { refused in
      defer { refused = [] }
      return refused.sorted()
    }
  }

  /// Runs `body`, an action checked through the attempt it gets. A confirmation the check used is
  /// spent only if the action goes through: one that fails (a stale ref, a moved element) gives it
  /// back.
  func attempt<Value>(_ action: String, _ body: (Attempt) async throws -> Value) async throws
    -> Value
  {
    let attempt = Attempt(self, action: action)
    do {
      return try await body(attempt)
    } catch {
      attempt.giveBack()
      throw error
    }
  }

  /// One action's check (`tap e3`): refuses it when it would press a dangerous label the user
  /// hasn't confirmed, and holds the confirmations it used until the action ends.
  final class Attempt: Sendable {
    private let dangerous: DangerousLabels
    private let action: String
    private let held = Mutex<Set<String>>([])

    fileprivate init(_ dangerous: DangerousLabels, action: String) {
      self.dangerous = dangerous
      self.action = action
    }

    /// Also checks what's inside it: a cell is tapped by what its texts say.
    func check(_ node: ElementNode) throws {
      try check(node.preOrder.flatMap { [$0.label, $0.text].compactMap(\.self) })
    }

    /// Checks `answer` now when its label says what it presses, and otherwise returns the check
    /// of the prompt, so the session looks for one only when it must. `dismiss` presses the
    /// declining button, which is the way out.
    func check(answering answer: DeviceAlert.Action) throws -> DeviceSession.AlertCheck? {
      switch answer {
      case .dismiss: return nil
      case .tapButton(let label):
        try check([label])
        return nil
      // Which button agrees is the driver's call, so any dangerous one refuses it.
      case .accept:
        guard !dangerous.labels.isEmpty else { return nil }
        return { [self] alert in try check(alert.buttons) }
      }
    }

    fileprivate func giveBack() {
      let held = held.withLock { $0 }
      dangerous.confirmed.withLock { $0.formUnion(held) }
    }

    private func check(_ names: [String]) throws {
      guard !dangerous.labels.isEmpty else { return }
      let matches = Set(names.map(\.folded)).filter { dangerous.labels[$0] != nil }
      guard !matches.isEmpty else { return }
      // All or nothing, so a refusal spends none of the ones that were confirmed.
      let unconfirmed = dangerous.confirmed.withLock { confirmed in
        let missing = matches.subtracting(confirmed)
        if missing.isEmpty { confirmed.subtract(matches) }
        return missing
      }
      let labels = unconfirmed.compactMap { dangerous.labels[$0] }
      guard let missing = labels.min() else {
        held.withLock { $0.formUnion(matches) }
        return
      }
      dangerous.refused.withLock { $0.formUnion(labels) }
      throw CrampetError(
        code: .confirmationRequired,
        message: """
          \(missing.debugDescription) is a dangerous action in this project, so you may not \
          \(action) without the user's confirmation
          """,
        hint: """
          Call `ask_user` asking whether to go ahead, then end your turn; if the user agrees, do \
          it again
          """)
    }
  }
}

extension String {
  /// Whitespace runs (a no-break space included) as one space, without case, accents or width.
  fileprivate var folded: String {
    split(whereSeparator: \.isWhitespace).joined(separator: " ")
      .folding(options: [.caseInsensitive, .diacriticInsensitive, .widthInsensitive], locale: nil)
  }
}
