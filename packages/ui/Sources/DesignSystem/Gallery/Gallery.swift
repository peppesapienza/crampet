import SwiftUI

/// Every token and component on one page, to review the design system in both themes (D57)
/// before any screen uses it.
public struct Gallery: View {
  public init() {}

  public var body: some View {
    ScrollView {
      VStack(alignment: .leading, spacing: Space.xl) {
        Text("Crampet design system").font(.largeTitle.weight(.semibold))
        Section("Color") { Swatches() }
        HStack(alignment: .top, spacing: Space.lg) {
          Section("Type") { TypeScale() }
          Section("Space and radius") { Scales() }
        }
        HStack(alignment: .top, spacing: Space.lg) {
          Section("Buttons") { Buttons() }
          Section("Fields and keys") { Fields() }
        }
        Section("Status") { Statuses() }
        Section("Snapshot wireframe") { Wireframes() }
      }
      .padding(Space.xl)
      .frame(maxWidth: .infinity, alignment: .leading)
    }
    .foregroundStyle(.ink)
    .background(.canvas)
  }

  private struct Section<Content: View>: View {
    let title: LocalizedStringKey
    @ViewBuilder let content: Content

    init(_ title: LocalizedStringKey, @ViewBuilder content: () -> Content) {
      self.title = title
      self.content = content()
    }

    var body: some View {
      Panel(Text(title)) {
        VStack(alignment: .leading, spacing: Space.md) { content }
          .padding(Space.lg)
      }
    }
  }

  private struct Swatches: View {
    private static let tokens: [(String, Color)] = [
      ("canvas", .canvas), ("sidebar", .sidebar), ("surface", .surface), ("raised", .raised),
      ("hairline", .hairline), ("hairlineStrong", .hairlineStrong), ("ink", .ink),
      ("inkMuted", .inkMuted), ("inkSubtle", .inkSubtle), ("glacier", .glacier), ("iris", .iris),
      ("ember", .ember), ("pass", .pass),
      ("fail", .fail), ("running", .running), ("attention", .attention),
      ("syntaxKey", .syntaxKey), ("syntaxString", .syntaxString), ("syntaxValue", .syntaxValue),
    ]
    private static let swatchHeight: CGFloat = 44
    private static let columnWidth: CGFloat = 132
    @Environment(\.self) private var environment

    var body: some View {
      LazyVGrid(
        columns: [GridItem(.adaptive(minimum: Self.columnWidth), spacing: Space.sm)],
        alignment: .leading,
        spacing: Space.sm
      ) {
        ForEach(Self.tokens, id: \.0) { name, color in
          VStack(alignment: .leading, spacing: 0) {
            color.frame(height: Self.swatchHeight)
            Divider().overlay(.hairline)
            VStack(alignment: .leading, spacing: Space.xxs) {
              Text(name).font(.code)
              Text(color.resolve(in: environment).hex).font(.caption.monospaced())
                .foregroundStyle(.inkSubtle)
            }
            .padding(Space.sm)
          }
          .background(.raised)
          .clipShape(.rect(cornerRadius: Radius.group))
          .overlay {
            RoundedRectangle(cornerRadius: Radius.group)
              .strokeBorder(.hairline, lineWidth: Stroke.hairline)
          }
        }
      }
    }
  }

  private struct TypeScale: View {
    private static let labelWidth: CGFloat = 96

    var body: some View {
      Grid(alignment: .leadingFirstTextBaseline, verticalSpacing: Space.sm) {
        row("largeTitle", Text("Flows").font(.largeTitle.weight(.semibold)))
        row("title2", Text("Delete a single-use card").font(.title2.weight(.semibold)))
        row("headline", Text("Steps").font(.headline))
        row("body", Text("Confirm deleting the card in the alert").font(.body))
        row(
          "callout",
          Text("Passed 3 of 3 verification runs").font(.callout).foregroundStyle(.inkMuted))
        row(
          "caption",
          Text("ACTIVE SESSIONS").font(.caption.weight(.medium)).foregroundStyle(.inkSubtle))
        row("code", Text("pay.delete-card · s8").font(.code))
      }
    }

    private func row(_ name: String, _ sample: some View) -> some View {
      GridRow {
        Text(name).font(.caption.monospaced()).foregroundStyle(.inkSubtle)
          .frame(width: Self.labelWidth, alignment: .leading)
        sample
      }
    }
  }

  private struct Scales: View {
    private static let spaces: [(String, CGFloat)] = [
      ("xxs", Space.xxs), ("xs", Space.xs), ("sm", Space.sm), ("md", Space.md),
      ("lg", Space.lg), ("xl", Space.xl), ("xxl", Space.xxl),
    ]
    private static let radii: [(String, CGFloat)] = [
      ("badge", Radius.badge), ("control", Radius.control), ("group", Radius.group),
      ("panel", Radius.panel), ("sheet", Radius.sheet),
    ]
    private static let sample = CGSize(width: 72, height: 44)

    var body: some View {
      VStack(alignment: .leading, spacing: Space.lg) {
        HStack(alignment: .bottom, spacing: Space.md) {
          ForEach(Self.spaces, id: \.0) { name, value in
            VStack(spacing: Space.xs) {
              Rectangle().fill(Color.glacier.wash)
                .overlay { Rectangle().strokeBorder(.glacier, lineWidth: Stroke.hairline) }
                .frame(width: value, height: value)
              Text(name).font(.caption.monospaced()).foregroundStyle(.inkSubtle)
            }
          }
        }
        HStack(spacing: Space.md) {
          ForEach(Self.radii, id: \.0) { name, value in
            radiusSample(RoundedRectangle(cornerRadius: value), name)
          }
          radiusSample(Capsule(), "capsule")
        }
      }
    }

    private func radiusSample(_ shape: some InsettableShape, _ name: String) -> some View {
      shape.fill(.raised)
        .overlay { shape.strokeBorder(.hairlineStrong, lineWidth: Stroke.hairline) }
        .frame(width: Self.sample.width, height: Self.sample.height)
        .overlay(alignment: .bottom) {
          Text(name).font(.caption2.monospaced()).foregroundStyle(.inkSubtle)
            .padding(.bottom, Space.xs)
        }
    }
  }

  private struct Buttons: View {
    var body: some View {
      VStack(alignment: .leading, spacing: Space.md) {
        row
        row.controlSize(.small)
        row.disabled(true)
        HStack(spacing: Space.sm) {
          Button {
          } label: {
            HStack(spacing: Space.sm) {
              Label("Run", systemImage: "play.fill")
              KeyHint(KeyboardShortcut("r", modifiers: .command))
            }
          }
          .buttonStyle(.crampet(.primary))
          Button("New flow", systemImage: "sparkles") {}.buttonStyle(.crampet(.secondary))
        }
      }
    }

    private var row: some View {
      HStack(spacing: Space.sm) {
        Button("Accept heal") {}.buttonStyle(.crampet(.primary))
        Button("Open YAML") {}.buttonStyle(.crampet(.secondary))
        Button("Cancel") {}.buttonStyle(.crampet(.ghost))
        Button("Reject") {}.buttonStyle(.crampet(.destructive))
        Button("Author", systemImage: "sparkles") {}.buttonStyle(.crampet(.agent))
      }
    }
  }

  private struct Fields: View {
    @State private var query = ""
    @State private var intent = "Add a card and pay with it"
    @State private var tab = 0

    var body: some View {
      VStack(alignment: .leading, spacing: Space.md) {
        TextField("Search flows", text: $query).textFieldStyle(.crampet)
        TextField("Describe a journey", text: $intent).textFieldStyle(.crampet)
        TextField("Disabled", text: $query).textFieldStyle(.crampet).disabled(true)
        TabPicker(selection: $tab, tabs: [(0, "Steps"), (1, "YAML"), (2, "History")])
        HStack(spacing: Space.sm) {
          KeyHint("⌘K")
          KeyHint("⇧⌘R")
          KeyHint(.cancelAction)
          KeyHint(KeyboardShortcut("i", modifiers: [.option, .command]))
          KeyHint(KeyboardShortcut(.leftArrow, modifiers: []))
        }
      }
    }
  }

  private struct Statuses: View {
    private static let tones: [(String, StatusTone)] = [
      ("Queued", .neutral), ("Executing", .running), ("Passed", .pass), ("Failed", .fail),
      ("Needs input", .attention), ("Draft", .agent),
    ]

    var body: some View {
      VStack(alignment: .leading, spacing: Space.md) {
        HStack(spacing: Space.lg) {
          ForEach(Self.tones, id: \.0) { title, tone in
            HStack(spacing: Space.sm) {
              StatusDot(tone)
              Text(title).font(.callout).foregroundStyle(.inkMuted)
            }
          }
        }
        HStack(spacing: Space.sm) {
          ForEach(Self.tones, id: \.0) { title, tone in
            StatusBadge(title, tone: tone)
          }
          StatusBadge("Proposal", systemImage: "sparkles", tone: .agent)
          StatusBadge("locked", systemImage: "lock.fill", tone: .neutral)
        }
        HStack(spacing: Space.sm) {
          ForEach(SelectorGrade.allCases, id: \.self) { SelectorGradeBadge($0) }
        }
      }
    }
  }
}

extension Gallery {
  /// A step's screen with its match, and a divergence's with the nearest misses.
  private struct Wireframes: View {
    private static let screen = CGSize(width: 402, height: 874)

    private static func boxes(last: SnapshotWireframe.Emphasis) -> [SnapshotWireframe.Box] {
      [
        .init(id: "title", frame: CGRect(x: 16, y: 120, width: 370, height: 46), label: "Pay"),
        .init(id: "card", frame: CGRect(x: 16, y: 180, width: 370, height: 170), label: "card"),
        .init(
          id: "alert", frame: CGRect(x: 66, y: 330, width: 270, height: 190), label: nil,
          isSurface: true),
        .init(id: "cancel", frame: CGRect(x: 66, y: 470, width: 135, height: 50), label: "Cancel"),
        .init(
          id: "delete", frame: CGRect(x: 201, y: 470, width: 135, height: 50), label: "Delete",
          emphasis: last),
      ]
    }

    var body: some View {
      HStack(spacing: Space.xl) {
        SnapshotWireframe(screen: Self.screen, boxes: Self.boxes(last: .matched)).frame(width: 160)
        SnapshotWireframe(screen: Self.screen, boxes: Self.boxes(last: .nearest)).frame(width: 160)
      }
    }
  }
}

extension Color.Resolved {
  /// `#RRGGBB`, to check a swatch against the design.
  fileprivate var hex: String {
    "#" + [red, green, blue].map { String(format: "%02X", Int(($0 * 255).rounded())) }.joined()
  }
}

#Preview("Dark") {
  Gallery().preferredColorScheme(.dark).frame(width: 1080, height: 900)
}

#Preview("Light") {
  Gallery().preferredColorScheme(.light).frame(width: 1080, height: 900)
}
