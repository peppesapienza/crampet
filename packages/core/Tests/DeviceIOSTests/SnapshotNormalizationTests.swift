import CrampetDevice
import CrampetDriver
import CrampetPrimitives
import Foundation
import Testing

@testable import CrampetDeviceIOS

struct SnapshotNormalizationTests {
  @Test func numbersRefsInPreOrderAcrossAppAndSystem() {
    let snapshot = normalize(
      app: node(
        .application,
        children: [node(.button, label: "A", children: [node(.staticText, label: "A")])]),
      system: [node(.alert, label: "Save Password?")])
    #expect(snapshot.root.ref == ElementRef(1))
    #expect(snapshot.root.children[0].ref == ElementRef(2))
    #expect(snapshot.root.children[0].children[0].ref == ElementRef(3))
    #expect(snapshot.system[0].ref == ElementRef(4))
    #expect(snapshot.system[0].role == .alert)
    #expect(snapshot.screen == Size(width: 402, height: 874))
  }

  @Test func mapsAttributesAndKeepsTheNativeType() {
    let raw = node(
      .toolbarButton, identifier: "", label: "Done", title: "", value: "", placeholder: "",
      isEnabled: false, isSelected: true, hasFocus: true)
    let button = normalize(app: raw).root
    #expect(button.role == .button)
    #expect(button.nativeType == "toolbarButton")
    #expect(button.identifier == nil, "XCTest reports a missing attribute as an empty string")
    #expect(button.label == "Done")
    #expect(button.text == nil && button.value == nil && button.placeholder == nil)
    #expect(button.traits == [.selected, .focused])

    let text = normalize(app: node(.staticText, label: "Welcome back")).root
    #expect(text.text == "Welcome back", "static text carries its text in the label")
    #expect(normalize(app: node(.collectionView)).root.traits == [.enabled, .scrollable])
  }

  @Test func splitsRolesOnlyWhereBehaviourDiffers() {
    let roles: [ElementType: Role] = [
      .toolbarButton: .button, .menuButton: .menuButton, .popUpButton: .menuButton,
      .disclosureTriangle: .disclosure, .radioButton: .radio, .checkBox: .checkbox,
      .toggle: .switch, .other: .container, "android.widget.Spinner": .unknown,
    ]
    for (type, role) in roles {
      #expect(normalize(app: node(type)).root.role == role, "\(type)")
    }
  }

  @Test func aButtonInATabBarIsATab() {
    let tabBar = normalize(
      app: node(
        .tabBar,
        children: [node(.other, children: [node(.button, identifier: "house", label: "Home")])])
    ).root
    #expect(tabBar.children[0].children[0].role == .tab)
    #expect(normalize(app: node(.button, label: "Home")).root.role == .button)
  }

  @Test func tagsOnlyTheNavigationBarsBackButton() {
    let bar = normalize(
      app: node(
        .navigationBar,
        children: [
          node(.button, identifier: "BackButton", label: "Home"),
          node(.button, identifier: "Cancel", label: "Cancel"),
        ])
    ).root
    #expect(bar.children[0].traits.contains(.goesBack))
    #expect(!bar.children[1].traits.contains(.goesBack))
    #expect(
      !normalize(app: node(.button, identifier: "BackButton")).root.traits.contains(.goesBack),
      "a button outside a navigation bar doesn't go back")
  }

  @Test func leavesTheUnlabelledBackButtonLeftAfterAPop() {
    // iOS 27 keeps it in the root screen's bar for about a second after a pop (#253).
    let bar = normalize(
      app: node(.navigationBar, children: [node(.button, identifier: "BackButton")])
    ).root
    #expect(!bar.children[0].traits.contains(.goesBack))
  }

  @Test func recognisesScrollIndicatorsByShape() {
    // As on the fixture's Pay tab: the list runs under the bars, the indicator only along the
    // content between them.
    let listFrame = Rect(x: 0, y: 0, width: 402, height: 874)
    let list = normalize(
      app: node(
        .collectionView, frame: listFrame,
        children: [
          node(
            .other, label: "Vertical scroll bar, 3 pages", value: "0%",
            frame: Rect(x: 369, y: 116, width: 30, height: 675), children: [node(.other)]),
          node(
            .other, label: "Section index", frame: Rect(x: 380, y: 116, width: 22, height: 675),
            children: [node(.button, label: "A"), node(.button, label: "B")]),
          node(.other, label: "Banner", frame: Rect(x: 0, y: 116, width: 402, height: 60)),
          node(.other, label: "Divider", frame: Rect(x: 200, y: 116, width: 1, height: 675)),
          node(
            .other, identifier: "sidebar", label: "Index",
            frame: Rect(x: 380, y: 116, width: 22, height: 675)),
        ])
    ).root
    #expect(
      list.children.map(\.role) == [.scrollBar, .container, .container, .container, .container])
  }

  // MARK: Helpers

  private func normalize(app: RawSnapshot.Node, system: [RawSnapshot.Node] = []) -> Snapshot {
    Snapshot(
      RawSnapshot(
        app: app, system: system, screen: Size(width: 402, height: 874), orientation: .portrait,
        durationMs: 10),
      generation: 1, appID: "app", takenAt: .now)
  }

  private func node(
    _ type: ElementType, identifier: String? = nil, label: String? = nil, title: String? = nil,
    value: String? = nil, placeholder: String? = nil,
    frame: Rect = Rect(x: 0, y: 0, width: 100, height: 44), isEnabled: Bool = true,
    isSelected: Bool = false, hasFocus: Bool = false, children: [RawSnapshot.Node] = []
  ) -> RawSnapshot.Node {
    RawSnapshot.Node(
      elementType: type, identifier: identifier, label: label, title: title, value: value,
      placeholder: placeholder, frame: frame, isEnabled: isEnabled, isSelected: isSelected,
      hasFocus: hasFocus, children: children)
  }
}
