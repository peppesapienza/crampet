import CrampetDevice
import CrampetDeviceTestSupport
import CrampetPrimitives
import Foundation
import Testing

struct ElementFingerprintTests {
  @Test func describesTheElementAndWhatItsNestedIn() throws {
    let snapshot = payScreen()
    let card = try #require(snapshot.root.preOrder.first { $0.label == "Single-use card" })

    #expect(
      snapshot.fingerprint(of: card.ref)
        == ElementFingerprint(
          role: .button, label: "Single-use card", frame: card.frame,
          ancestry: [
            .init(role: .cell), .init(role: .list, identifier: "tab.pay"), .init(role: .window),
          ]
        ))
  }

  @Test func isTheSameOnAnUnchangedScreen() {
    // The same screen taken again: other refs, generation and time.
    let first = payScreen(firstRef: 2, generation: 1)
    let again = payScreen(firstRef: 40, generation: 9)

    let pairs = zip(first.root.preOrder, again.root.preOrder)
    #expect(pairs.allSatisfy { first.fingerprint(of: $0.ref) == again.fingerprint(of: $1.ref) })
  }

  @Test func ignoresStateThatIsntTheElements() {
    // Focus and selection come and go; they aren't what the element is.
    func field(_ traits: ElementNode.Traits) -> Snapshot {
      Snapshot(app: [
        ElementNode(
          ref: ElementRef(2), role: .textField, nativeType: "TextField", identifier: "otp.code",
          frame: Rect(x: 20, y: 200, width: 300, height: 44), traits: traits)
      ])
    }

    #expect(
      field(.enabled).fingerprint(of: ElementRef(2))
        == field([.enabled, .focused]).fingerprint(of: ElementRef(2)))
  }

  @Test func tellsApartEveryElementOfAScreen() throws {
    // Look-alikes included: two rows with the same text differ by frame, and the "Edit" button of
    // each card by the card it's in.
    let snapshot = payScreen()
    let elements = snapshot.root.preOrder
    let fingerprints = Set(elements.compactMap { snapshot.fingerprint(of: $0.ref) })
    #expect(fingerprints.count == elements.count)

    let edits = elements.filter { $0.label == "Edit" }
    try #require(edits.count == 2)
    #expect(
      snapshot.fingerprint(of: edits[0].ref)?.ancestry.first
        == .init(role: .cell, label: "Visa ending 4242"))
    #expect(
      snapshot.fingerprint(of: edits[1].ref)?.ancestry.first
        == .init(role: .cell, label: "Amex ending 1005"))
  }

  /// SwiftUI on iOS 27 nests each alert button in a twin with the same role, label and
  /// identifier: one element, which selectors count as the outer one (D21).
  @Test func countsANestedTwinAsTheOuterOne() {
    let inner = ElementNode(
      ref: ElementRef(4), role: .button, nativeType: "Button", identifier: "suc.deleteConfirm",
      label: "Delete", text: "Delete", frame: Rect(x: 64, y: 424, width: 272, height: 36))
    let outer = ElementNode(
      ref: ElementRef(3), role: .button, nativeType: "Button", identifier: "suc.deleteConfirm",
      label: "Delete", frame: Rect(x: 60, y: 420, width: 280, height: 44), children: [inner])
    let alert = ElementNode(
      ref: ElementRef(2), role: .alert, nativeType: "Alert", label: "Delete card?",
      frame: Rect(x: 40, y: 300, width: 320, height: 200), children: [outer])
    let snapshot = Snapshot(app: [alert])

    #expect(snapshot.fingerprint(of: inner.ref) == snapshot.fingerprint(of: outer.ref))
    #expect(snapshot.fingerprint(of: inner.ref)?.frame == outer.frame)
  }

  @Test func marksSystemSurfaces() throws {
    let allow = ElementNode(
      ref: ElementRef(3), role: .button, nativeType: "Button", label: "Allow Once",
      frame: Rect(x: 60, y: 460, width: 280, height: 44))
    let prompt = ElementNode(
      ref: ElementRef(2), role: .alert, nativeType: "Alert",
      label: "Allow “SampleApp” to use your location?",
      frame: Rect(x: 40, y: 300, width: 320, height: 260), children: [allow])
    let snapshot = Snapshot(app: [], system: [prompt])

    let fingerprint = try #require(snapshot.fingerprint(of: allow.ref))
    #expect(fingerprint.isSystem)
    #expect(fingerprint.ancestry == [.init(role: .alert, label: prompt.label)])
    #expect(snapshot.fingerprint(of: prompt.ref)?.ancestry == [])
    #expect(snapshot.fingerprint(of: ElementRef(999)) == nil)
  }

  @Test func sessionFingerprintsTheLatestScreen() async throws {
    let continueButton = ScriptedDriver.Element(.button, "Button", label: "Continue")
    let allow = ScriptedDriver.Element(.button, "Button", label: "Allow")
    let session = DeviceSession(ScriptedDriver(screens: [[continueButton]], system: [allow]))

    let snapshot = try await session.observe()
    let button = snapshot.root.children[0]
    #expect(try await session.fingerprint(of: button.ref) == snapshot.fingerprint(of: button.ref))
    // Unlike acting on it, describing an element on a system surface is fine.
    #expect(try await session.fingerprint(of: snapshot.system[0].ref).isSystem)

    let stale = await #expect(throws: CrampetError.self) {
      try await session.fingerprint(of: ElementRef(999))
    }
    #expect(stale?.code == .invalidArguments)
  }

  /// The fixture app's Pay tab with two saved cards, refs numbered from `firstRef` below the
  /// application (e1).
  private func payScreen(firstRef: Int = 2, generation: Int = 1) -> Snapshot {
    var next = firstRef
    func node(
      _ role: Role, identifier: String? = nil, label: String? = nil, text: String? = nil,
      y: Double, height: Double = 44, children: [ElementNode] = []
    ) -> ElementNode {
      defer { next += 1 }
      return ElementNode(
        ref: ElementRef(next), role: role, nativeType: role.rawValue, identifier: identifier,
        label: label, text: text, frame: Rect(x: 0, y: y, width: 400, height: height),
        children: children)
    }
    func row(_ text: String, y: Double) -> ElementNode {
      node(.cell, y: y, children: [node(.staticText, text: text, y: y)])
    }
    func card(_ label: String, y: Double) -> ElementNode {
      node(
        .cell, label: label, y: y,
        children: [node(.staticText, text: label, y: y), node(.button, label: "Edit", y: y)])
    }
    let list = node(
      .list, identifier: "tab.pay", y: 100, height: 700,
      children: [
        row("Transfer", y: 100), row("Fees", y: 144), card("Visa ending 4242", y: 188),
        card("Amex ending 1005", y: 232),
        node(.cell, y: 276, children: [node(.button, label: "Single-use card", y: 276)]),
        row("Fees", y: 320),
      ])
    let window = node(
      .window, y: 0, height: 800,
      children: [node(.navigationBar, identifier: "Pay", y: 0, height: 100), list])
    return Snapshot(app: [window], generation: generation)
  }
}
