import CrampetDevice
import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetPersistence

struct SnapshotFileTests {
  static let frame = Rect(x: 0, y: 0, width: 402, height: 874)

  /// An app with a disabled button two levels down, under an alert with its own button.
  static let snapshot = Snapshot(
    generation: 3, appID: "app",
    root: ElementNode(
      ref: ElementRef(1), role: .application, nativeType: "application", frame: frame,
      children: [
        ElementNode(
          ref: ElementRef(2), role: .container, nativeType: "other", frame: frame,
          children: [
            ElementNode(
              ref: ElementRef(3), role: .button, nativeType: "button", label: "Continue",
              frame: frame, traits: [])
          ]),
        ElementNode(
          ref: ElementRef(4), role: .staticText, nativeType: "staticText", text: "Sign in",
          frame: frame),
      ]),
    system: [
      ElementNode(
        ref: ElementRef(5), role: .alert, nativeType: "alert", label: "Wrong PIN", frame: frame,
        children: [
          ElementNode(
            ref: ElementRef(6), role: .button, nativeType: "button", label: "OK", frame: frame)
        ])
    ],
    screen: Size(width: 402, height: 874), takenAt: Date(timeIntervalSince1970: 1_793_187_027))

  @Test func writesOneElementPerLineAndReadsTheTreesBack() async throws {
    try await withTemporaryFolder { location in
      let file = location.appending(path: "s1.snapshot.json")
      try SnapshotFile(Self.snapshot).data().write(to: file)

      let frame = #"{"height":874,"width":402,"x":0,"y":0}"#
      #expect(
        try String(contentsOf: file, encoding: .utf8) == """
          {"appID":"app","generation":3,"screen":{"height":874,"width":402},\
          "takenAt":"2026-10-28T11:30:27Z","elements":[
          {"frame":\(frame),"nativeType":"application","ref":"e1","role":"application"},
          {"frame":\(frame),"nativeType":"other","parent":"e1","ref":"e2","role":"container"},
          {"frame":\(frame),"label":"Continue","nativeType":"button","parent":"e2","ref":"e3",\
          "role":"button","traits":0},
          {"frame":\(frame),"nativeType":"staticText","parent":"e1","ref":"e4",\
          "role":"staticText","text":"Sign in"}
          ],"system":[
          {"frame":\(frame),"label":"Wrong PIN","nativeType":"alert","ref":"e5","role":"alert"},
          {"frame":\(frame),"label":"OK","nativeType":"button","parent":"e5","ref":"e6",\
          "role":"button"}
          ]}

          """)
      #expect(try SessionFolder.snapshot(at: file) == Self.snapshot)
    }
  }

  @Test func aFileWithoutOneAppTreeIsAnError() async throws {
    try await withTemporaryFolder { location in
      let file = location.appending(path: "s1.snapshot.json")
      try Data(
        """
        {"appID":"app","generation":1,"screen":{"height":1,"width":1},\
        "takenAt":"2026-10-28T11:30:27Z","elements":[],"system":[]}
        """.utf8
      ).write(to: file)

      await expectCode(.storageFailed) { try SessionFolder.snapshot(at: file) }
    }
  }
}
