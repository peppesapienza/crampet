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
            .init(role: .cell),
            .init(role: .list, identifier: "tab.pay"),
            .init(role: .window),
          ]))
  }

  @Test func isTheSameOnAnUnchangedScreen() {
    // The same screen taken again: other refs, generation and time.
    let first = payScreen(firstRef: 1, generation: 1, takenAt: Date(timeIntervalSince1970: 0))
    let again = payScreen(firstRef: 40, generation: 9, takenAt: Date(timeIntervalSince1970: 60))

    let pairs = zip(first.root.preOrder, again.root.preOrder)
    #expect(pairs.allSatisfy { first.fingerprint(of: $0.ref) == again.fingerprint(of: $1.ref) })
  }

  @Test func ignoresStateThatIsntTheElements() {
    // Focus and selection come and go; they aren't what the element is.
    let field = ElementNode(
      ref: ElementRef(2), role: .textField, nativeType: "TextField", identifier: "otp.code",
      frame: Rect(x: 20, y: 200, width: 300, height: 44))
    let focused = ElementNode(
      ref: ElementRef(2), role: .textField, nativeType: "TextField", identifier: "otp.code",
      frame: Rect(x: 20, y: 200, width: 300, height: 44), traits: [.enabled, .focused])

    #expect(
      Snapshot(app: [field]).fingerprint(of: ElementRef(2))
        == Snapshot(app: [focused]).fingerprint(of: ElementRef(2)))
  }

  @Test func tellsApartEveryElementOfAScreen() {
    // Look-alikes included: the "Edit" button of each card, and two rows with the same text.
    let snapshot = payScreen()
    let elements = snapshot.root.preOrder
    let fingerprints = Set(elements.compactMap { snapshot.fingerprint(of: $0.ref) })

    #expect(fingerprints.count == elements.count)
  }

  @Test func tellsApartLookAlikesByWhereTheyAre() throws {
    let snapshot = payScreen()
    let edits = snapshot.root.preOrder.filter { $0.label == "Edit" }
    let fees = snapshot.root.preOrder.filter { $0.text == "Fees" }
    try #require(edits.count == 2 && fees.count == 2)

    let (visa, amex) = (
      snapshot.fingerprint(of: edits[0].ref), snapshot.fingerprint(of: edits[1].ref)
    )
    #expect(visa?.ancestry.first == .init(role: .cell, label: "Visa ending 4242"))
    #expect(amex?.ancestry.first == .init(role: .cell, label: "Amex ending 1005"))

    let (upper, lower) = (
      snapshot.fingerprint(of: fees[0].ref), snapshot.fingerprint(of: fees[1].ref)
    )
    #expect(upper?.ancestry == lower?.ancestry)
    #expect(upper?.frame != lower?.frame)
  }

  /// SwiftUI on iOS 27 nests each alert button in a twin with the same label and identifier: one
  /// element to a user, so the outer twin isn't the inner one's ancestor (D21).
  @Test func countsANestedTwinOnce() {
    let frame = Rect(x: 60, y: 420, width: 280, height: 44)
    let inner = ElementNode(
      ref: ElementRef(4), role: .button, nativeType: "Button", identifier: "suc.deleteConfirm",
      label: "Delete", frame: frame)
    let outer = ElementNode(
      ref: ElementRef(3), role: .button, nativeType: "Button", identifier: "suc.deleteConfirm",
      label: "Delete", frame: frame, children: [inner])
    let alert = ElementNode(
      ref: ElementRef(2), role: .alert, nativeType: "Alert", label: "Delete card?",
      frame: Rect(x: 40, y: 300, width: 320, height: 200), children: [outer])
    let snapshot = Snapshot(app: [alert])

    #expect(
      snapshot.fingerprint(of: inner.ref)?.ancestry == [.init(role: .alert, label: "Delete card?")])
    #expect(snapshot.fingerprint(of: inner.ref) == snapshot.fingerprint(of: outer.ref))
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
  }

  @Test func isNilForARefNotInTheSnapshot() {
    #expect(payScreen().fingerprint(of: ElementRef(999)) == nil)
  }

  @Test func survivesEncoding() throws {
    let snapshot = payScreen()
    let card = try #require(snapshot.root.preOrder.first { $0.label == "Single-use card" })
    let fingerprint = try #require(snapshot.fingerprint(of: card.ref))

    let data = try JSONEncoder().encode(fingerprint)
    #expect(try JSONDecoder().decode(ElementFingerprint.self, from: data) == fingerprint)
  }

  @Test func sessionFingerprintsTheLatestScreen() async throws {
    let continueButton = ScriptedDriver.Element(.button, "Button", label: "Continue")
    let allow = ScriptedDriver.Element(.button, "Button", label: "Allow")
    let session = DeviceSession(ScriptedDriver(screens: [[continueButton]], system: [allow]))

    let noScreen = await #expect(throws: CrampetError.self) {
      try await session.fingerprint(of: ElementRef(2))
    }
    #expect(noScreen?.code == .invalidArguments)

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

  /// The fixture app's Pay tab with two saved cards, refs numbered from `firstRef`.
  private func payScreen(
    firstRef: Int = 1, generation: Int = 1, takenAt: Date = Date(timeIntervalSince1970: 0)
  ) -> Snapshot {
    var next = firstRef
    func node(
      _ role: Role, identifier: String? = nil, label: String? = nil, text: String? = nil,
      y: Double, height: Double = 44, children: [ElementNode] = []
    ) -> ElementNode {
      defer { next += 1 }
      return ElementNode(
        ref: ElementRef(next), role: role, nativeType: role.rawValue, identifier: identifier,
        label: label, text: text, frame: Rect(x: 0, y: y, width: 402, height: height),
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
      .window, y: 0, height: 874,
      children: [node(.navigationBar, identifier: "Pay", y: 0, height: 100), list])
    let root = node(.application, label: "SampleApp", y: 0, height: 874, children: [window])
    return Snapshot(
      generation: generation, appID: "app", root: root, system: [],
      screen: Size(width: 402, height: 874), takenAt: takenAt)
  }
}

extension Snapshot {
  /// App `"app"` on a 402×874 screen with `elements` under the application (e1).
  fileprivate init(app elements: [ElementNode], system: [ElementNode] = []) {
    let root = ElementNode(
      ref: ElementRef(1), role: .application, nativeType: "application",
      frame: Rect(x: 0, y: 0, width: 402, height: 874), children: elements)
    self.init(
      generation: 1, appID: "app", root: root, system: system,
      screen: Size(width: 402, height: 874), takenAt: Date(timeIntervalSince1970: 0))
  }
}
