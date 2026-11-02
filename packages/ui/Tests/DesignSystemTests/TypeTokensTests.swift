import AppKit
import Foundation
import Testing

/// The app uses the system's text styles as they are (D58), so nothing is generated for them; the
/// prototype sets text at the sizes tokens.json gives (ADR-0018). This keeps the two equal when a
/// macOS release changes a style.
struct TypeTokensTests {
  private struct Tokens: Decodable {
    struct TextStyle: Decodable {
      let name: String
      let size: Double
      let weight: Int
    }
    struct TypeScale: Decodable {
      let styles: [TextStyle]
    }
    let type: TypeScale
  }

  private static let styles: [String: NSFont.TextStyle] = [
    "body": .body, "callout": .callout, "caption": .caption1, "headline": .headline,
    "title2": .title2, "largeTitle": .largeTitle,
  ]

  @Test func eachTextStyleHasTheSizeAndWeightTheTokensGive() throws {
    // …/packages/ui/Tests/DesignSystemTests/TypeTokensTests.swift
    let ui = URL(filePath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
      .deletingLastPathComponent()
    let tokens = try JSONDecoder().decode(
      Tokens.self, from: Data(contentsOf: ui.appending(path: "Tokens/tokens.json")))

    #expect(Set(tokens.type.styles.map(\.name)) == Set(Self.styles.keys))
    for style in tokens.type.styles {
      let textStyle = try #require(Self.styles[style.name])
      let font = NSFont.preferredFont(forTextStyle: textStyle)
      let isBold = font.fontDescriptor.symbolicTraits.contains(.bold)
      #expect(Double(font.pointSize) == style.size, "\(style.name)")
      #expect((isBold ? 700 : 400) == style.weight, "\(style.name)")
    }
  }
}
