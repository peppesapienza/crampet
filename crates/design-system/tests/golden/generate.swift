// Writes tokens.json from the Swift design system (packages/ui/Sources/DesignSystem), the reference
// crampet-design-system's tokens are checked against (tests/tokens.rs, #302). It's a Swift Testing
// test so it can read the module's own values; it isn't compiled from here. To regenerate:
//
//   cp crates/design-system/tests/golden/generate.swift packages/ui/Tests/DesignSystemTests/
//   CRAMPET_TOKENS_JSON=$PWD/crates/design-system/tests/golden/tokens.json \
//     swift test --package-path packages/ui --filter GoldenGeneration
//   rm packages/ui/Tests/DesignSystemTests/generate.swift
//
// Colours are each asset-catalog colour resolved under the light and the dark appearance, in sRGB;
// text styles are SwiftUI's own, resolved on macOS; durations are read from
// the sources, since they're literals inside the views.

import AppKit
import Foundation
import SwiftUI
import Testing

@testable import CrampetDesignSystem

struct GoldenGeneration {
  @Test func tokens() throws {
    guard let path = ProcessInfo.processInfo.environment["CRAMPET_TOKENS_JSON"] else { return }
    let colors: [(String, Color)] = [
      ("canvas", .canvas), ("sidebar", .sidebar), ("surface", .surface), ("raised", .raised),
      ("hairline", .hairline), ("hairlineStrong", .hairlineStrong), ("ink", .ink),
      ("inkMuted", .inkMuted), ("inkSubtle", .inkSubtle), ("glacier", .glacier), ("iris", .iris),
      ("ember", .ember), ("primaryAction", .primaryAction),
      ("primaryActionInk", .primaryActionInk), ("pass", .pass), ("fail", .fail),
      ("running", .running), ("attention", .attention), ("syntaxKey", .syntaxKey),
      ("syntaxString", .syntaxString), ("syntaxValue", .syntaxValue),
    ]
    var colorJSON: [String: Any] = [:]
    for (name, color) in colors {
      colorJSON[name] = ["light": resolved(color, .aqua), "dark": resolved(color, .darkAqua)]
    }
    let styles: [(String, Font)] = [
      ("largeTitle", .largeTitle), ("title2", .title2), ("headline", .headline),
      ("body", .body), ("callout", .callout), ("subheadline", .subheadline), ("caption", .caption),
      ("caption2", .caption2),
    ]
    let context = EnvironmentValues().fontResolutionContext
    var typeJSON: [String: Any] = [:]
    for (name, font) in styles {
      let resolved = font.resolve(in: context)
      typeJSON[name] = [
        "size": Double(resolved.pointSize), "weight": weightName(resolved.weight, ctFont: resolved.ctFont),
        // The font's own line height (ascent + descent + leading), what a line of `Text` takes.
        "lineHeight": rounded(
          Double(
            CTFontGetAscent(resolved.ctFont) + CTFontGetDescent(resolved.ctFont)
              + CTFontGetLeading(resolved.ctFont))),
      ]
    }
    let json: [String: Any] = [
      "colors": colorJSON,
      "washOpacity": rounded(Double(NSColor(Color.glacier.wash).alphaComponent)),
      "space": [
        "xxs": Space.xxs, "xs": Space.xs, "sm": Space.sm, "md": Space.md, "lg": Space.lg,
        "xl": Space.xl, "xxl": Space.xxl,
      ].mapValues(Double.init),
      "radius": [
        "badge": Radius.badge, "control": Radius.control, "group": Radius.group,
        "panel": Radius.panel, "sheet": Radius.sheet,
      ].mapValues(Double.init),
      "stroke": ["hairline": Stroke.hairline, "focusRing": Stroke.focusRing].mapValues(Double.init),
      "type": typeJSON,
      "durations": try durations(),
    ]
    let data = try JSONSerialization.data(
      withJSONObject: json, options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes])
    try (data + Data("\n".utf8)).write(to: URL(fileURLWithPath: path))
  }

  private func resolved(_ color: Color, _ appearance: NSAppearance.Name) -> [String: Any] {
    var out: [String: Any] = [:]
    NSAppearance(named: appearance)!.performAsCurrentDrawingAppearance {
      let ns = NSColor(color).usingColorSpace(.sRGB)!
      out = [
        "hex": String(
          format: "#%02X%02X%02X", Int((ns.redComponent * 255).rounded()),
          Int((ns.greenComponent * 255).rounded()), Int((ns.blueComponent * 255).rounded())),
        "alpha": rounded(Double(ns.alphaComponent)),
      ]
    }
    return out
  }

  private func rounded(_ value: Double) -> Double { (value * 1000).rounded() / 1000 }

  /// The weight's name; one SwiftUI resolves to an unnamed weight (headline) is named after its
  /// font's weight trait, the nearest of AppKit's.
  private func weightName(_ weight: Font.Weight, ctFont: CTFont) -> String {
    let names: [(Font.Weight, String)] = [
      (Font.Weight.ultraLight, "ultraLight"), (.thin, "thin"), (.light, "light"),
      (.regular, "regular"), (.medium, "medium"), (.semibold, "semibold"), (.bold, "bold"),
      (.heavy, "heavy"), (.black, "black"),
    ]
    if let name = names.first(where: { $0.0 == weight })?.1 { return name }
    let traits = CTFontCopyTraits(ctFont) as? [CFString: Any]
    let trait = (traits?[kCTFontWeightTrait] as? NSNumber)?.doubleValue ?? 0
    let appKit: [(NSFont.Weight, String)] = [
      (.ultraLight, "ultraLight"), (.thin, "thin"), (.light, "light"), (.regular, "regular"),
      (.medium, "medium"), (.semibold, "semibold"), (.bold, "bold"), (.heavy, "heavy"),
      (.black, "black"),
    ]
    return appKit.min { abs($0.0.rawValue - trait) < abs($1.0.rawValue - trait) }!.1
  }

  /// Every `duration: <seconds>` literal in the design system's sources, by file.
  private func durations() throws -> [String: [Double]] {
    let sources = URL(fileURLWithPath: #filePath)
      .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
      .appendingPathComponent("Sources/DesignSystem")
    var found: [String: [Double]] = [:]
    let files = FileManager.default.enumerator(at: sources, includingPropertiesForKeys: nil)!
    for case let file as URL in files where file.pathExtension == "swift" {
      let text = try String(contentsOf: file, encoding: .utf8)
      for match in text.matches(of: /duration: ([0-9.]+)/) {
        found[file.deletingPathExtension().lastPathComponent, default: []].append(
          Double(match.1)!)
      }
    }
    return found
  }
}
