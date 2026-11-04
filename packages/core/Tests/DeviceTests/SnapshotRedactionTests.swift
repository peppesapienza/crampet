import CrampetDevice
import CrampetPrimitives
import Foundation
import Testing

struct SnapshotRedactionTests {
  @Test func secretsAreShownByNameEverywhereTheyAppear() {
    let field = ElementNode(
      ref: ElementRef(2), role: .textField, nativeType: "TextField", identifier: "pin",
      value: "pin 1234 then 12345", frame: Rect(x: 0, y: 0, width: 10, height: 10))
    let alert = ElementNode(
      ref: ElementRef(3), role: .alert, nativeType: "Alert", label: "Wrong PIN 12345",
      frame: Rect(x: 0, y: 0, width: 10, height: 10))
    let snapshot = Snapshot(
      generation: 7, appID: "app",
      root: ElementNode(
        ref: ElementRef(1), role: .application, nativeType: "Application",
        frame: Rect(x: 0, y: 0, width: 10, height: 10), children: [field]),
      system: [alert], screen: Size(width: 10, height: 10), takenAt: .now)

    let redacted = snapshot.redactingSecrets(["PIN": "1234", "LONG_PIN": "12345", "EMPTY": ""])

    // The longer secret is replaced whole, not as the shorter one plus a digit.
    #expect(redacted.root.children[0].value == "pin ${secrets.PIN} then ${secrets.LONG_PIN}")
    #expect(redacted.root.children[0].identifier == "pin")
    #expect(redacted.system[0].label == "Wrong PIN ${secrets.LONG_PIN}")
    #expect(redacted.generation == 7)
    #expect(snapshot.redactingSecrets([:]) == snapshot)

    // Both appear, the alert's in a system surface; empty and absent values never match.
    #expect(
      snapshot.secretsShown(["LONG_PIN": "12345", "PIN": "1234", "EMPTY": "", "OTHER": "999"])
        == ["LONG_PIN", "PIN"])
    #expect(redacted.secretsShown(["PIN": "1234", "LONG_PIN": "12345"]).isEmpty)
  }
}
