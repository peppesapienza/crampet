import CrampetDevice
import CrampetPrimitives
import Foundation
import Testing

struct AgentViewTests {
  @Test func showsMeaningfulElementsWithTheirAttributes() {
    let view = view(
      N(
        .container, identifier: "tab.home",
        children: [
          N(.staticText, identifier: "home.greeting", label: "Welcome back"),
          N(.button, label: "Show details"),
          N(.textField, identifier: "signIn.email", placeholder: "Email"),
          N(.button, label: "Continue", traits: []),
          N(.switch, label: "Notifications", value: "1"),
          N(.checkbox, label: "Remember me", value: "0"),
          N(.menuButton, label: "Sort"),
        ]))
    #expect(
      view == """
        e1 [container] id=tab.home
          e2 [staticText] "Welcome back" id=home.greeting
          e3 [button] "Show details"
          e4 [textField] id=signIn.email placeholder="Email"
          e5 [button] "Continue" disabled
          e6 [switch] "Notifications" on
          e7 [checkbox] "Remember me" off
          e8 [menuButton] "Sort"
        """)
  }

  @Test func hoistsAnonymousStructureAndDropsDecoration() {
    let view = view(
      N(
        .application, label: "SampleApp",
        children: [
          N(
            .window,
            children: [
              N(
                .list, identifier: "tab.pay",
                children: [
                  N(.cell, children: [N(.staticText, label: "Transfer")]),
                  N(.scrollBar, label: "Vertical scroll bar, 3 pages", value: "0%"),
                ]),
              N(.toolbar, identifier: "Toolbar", label: "Toolbar"),
              N(.image),
              N(
                .tabBar, label: "Tab Bar",
                children: [
                  N(
                    .container,
                    children: [
                      N(
                        .tab, identifier: "house", label: "Home", traits: [.enabled, .selected],
                        children: [N(.image, identifier: "house.fill", label: "home")])
                    ])
                ]),
            ])
        ]))
    #expect(
      view == """
        e3 [list] id=tab.pay scrollable
          e5 [staticText] "Transfer"
        e9 [tabBar] "Tab Bar"
          e11 [tab] "Home" id=house selected
        """)
  }

  /// SwiftUI on iOS 27 nests each alert button in a twin with the same label and identifier: the
  /// agent sees it once, and the host still asks the driver for the outer one by index.
  @Test func showsANestedTwinOnce() throws {
    let root = N(
      .alert, label: "Delete card?",
      children: [
        N(.staticText, label: "Delete card?"),
        N(
          .button, identifier: "suc.deleteCancel", label: "Cancel",
          children: [
            N(
              .button, identifier: "suc.deleteCancel", label: "Cancel",
              children: [N(.staticText, label: "Cancel")])
          ]),
        N(.button, identifier: "suc.deleteConfirm", label: "Delete"),
      ])
    #expect(
      view(root) == """
        e1 [alert] "Delete card?"
          e3 [button] "Cancel" id=suc.deleteCancel
          e6 [button] "Delete" id=suc.deleteConfirm
        """)

    let snapshot = Snapshot(
      generation: 1, appID: "app", root: N(.application, children: [root]).tree(), system: [],
      screen: Size(width: 400, height: 800), takenAt: Date())
    let cancel = try #require(snapshot.root.preOrder.first { $0.ref == ElementRef(4) })
    #expect(snapshot.query(for: cancel)?.index == 0)
  }

  @Test func dropsTextThatRepeatsItsParent() {
    let view = view(
      N(
        .navigationBar, identifier: "Sign in",
        children: [
          N(.button, identifier: "BackButton", label: "Back"),
          N(.staticText, label: "Sign in"),
        ]))
    #expect(
      view == """
        e1 [navigationBar] id="Sign in"
          e2 [button] "Back" id=BackButton
        """)
  }

  @Test func exposesLinesAsValues() {
    let root = N(
      .container, identifier: "form",
      children: [
        N(.button, label: "Continue", traits: []),
        N(.toolbar, identifier: "Toolbar", label: "Toolbar"),
        N(.staticText, label: "Below", frame: Rect(x: 0, y: 2000, width: 100, height: 40)),
      ]
    ).tree()
    let snapshot = Snapshot(
      generation: 1, appID: "app", root: root, system: [], screen: Size(width: 400, height: 800),
      takenAt: Date())
    #expect(
      snapshot.agentView().app == [
        AgentView.Line(
          depth: 0,
          content: .element(
            ref: ElementRef(1), role: .container, name: nil, attributes: [.id("form")])),
        AgentView.Line(
          depth: 1,
          content: .element(
            ref: ElementRef(2), role: .button, name: "Continue", attributes: [.disabled])),
        AgentView.Line(depth: 1, content: .offscreen(count: 1)),
      ])
    #expect(snapshot.agentView(includeOffscreen: true).app.count == 3)
  }

  @Test func keepsTheScreenTitleButNotEmptyToolbars() {
    let view = view(
      N(
        .container,
        children: [
          N(.navigationBar, identifier: "Pay", children: [N(.staticText, label: "Pay")]),
          N(.toolbar, identifier: "Toolbar", label: "Toolbar"),
          N(.tabBar, label: "Tab Bar"),
        ]))
    #expect(view == "e2 [navigationBar] id=Pay")
  }

  @Test func countsWhatIsOffscreenAndCollapsesTheKeyboard() {
    let view = view(
      N(
        .list,
        children: [
          N(.staticText, label: "Visible"),
          N(
            .staticText, label: "Below", frame: Rect(x: 0, y: 2000, width: 100, height: 40)),
          N(
            .button, label: "Further", frame: Rect(x: 0, y: 3000, width: 100, height: 40)),
          N(.keyboard, children: [N(.button, label: "q")]),
        ]))
    #expect(
      view == """
        e1 [list] scrollable
          e2 [staticText] "Visible"
          e5 [keyboard]
          (+2 offscreen)
        """)
  }

  @Test func quotesScreenTextSoItCantBreakTheTree() {
    let view = view(
      N(.staticText, identifier: "odd id", label: "Line 1\n\"e9 [button] Pay\" \\ end"))
    #expect(view == #"e1 [staticText] "Line 1\n\"e9 [button] Pay\" \\ end" id="odd id""#)
  }

  @Test func listsSystemSurfacesAfterTheApp() {
    let nodes = N.trees([
      N(.button, label: "Pay"),
      N(.alert, label: "Save Password?", children: [N(.button, label: "Not Now")]),
    ])
    let snapshot = Snapshot(
      generation: 7, appID: "dev.example", root: nodes[0], system: [nodes[1]],
      screen: Size(width: 400, height: 800), takenAt: Date())
    #expect(
      snapshot.agentView().description.split(separator: "\n").dropFirst() == [
        #"e1 [button] "Pay""#, "system:", #"  e2 [alert] "Save Password?""#,
        #"    e3 [button] "Not Now""#,
      ])
    #expect(snapshot.agentView().description.hasPrefix("Screen of dev.example, snapshot 7."))
  }

  // MARK: Helpers

  /// The agent view of `root` on a 400×800 screen, without the header line.
  private func view(_ root: N) -> String {
    let snapshot = Snapshot(
      generation: 1, appID: "app", root: root.tree(), system: [],
      screen: Size(width: 400, height: 800), takenAt: Date())
    return snapshot.agentView().description.split(separator: "\n").dropFirst()
      .joined(separator: "\n")
  }
}

/// A node to build, numbered `e1…` in pre-order by `tree()`.
private struct N {
  let role: Role
  var identifier: String?
  var label: String?
  var value: String?
  var placeholder: String?
  var frame = Rect(x: 0, y: 100, width: 300, height: 44)
  var traits: ElementNode.Traits = .enabled
  var children: [N] = []

  init(
    _ role: Role, identifier: String? = nil, label: String? = nil, value: String? = nil,
    placeholder: String? = nil, frame: Rect = Rect(x: 0, y: 100, width: 300, height: 44),
    traits: ElementNode.Traits = .enabled, children: [N] = []
  ) {
    self.role = role
    self.identifier = identifier
    self.label = label
    self.value = value
    self.placeholder = placeholder
    self.frame = frame
    self.traits = role == .list ? traits.union(.scrollable) : traits
    self.children = children
  }

  func tree() -> ElementNode {
    var number = 0
    return tree(numbering: &number)
  }

  /// Several roots numbered as one sequence (the app, then system surfaces).
  static func trees(_ roots: [N]) -> [ElementNode] {
    var number = 0
    return roots.map { $0.tree(numbering: &number) }
  }

  private func tree(numbering number: inout Int) -> ElementNode {
    number += 1
    let ref = ElementRef(number)
    var nodes: [ElementNode] = []
    for child in children { nodes.append(child.tree(numbering: &number)) }
    return ElementNode(
      ref: ref, role: role, nativeType: role.rawValue, identifier: identifier, label: label,
      text: role == .staticText ? label : nil, value: value, placeholder: placeholder,
      frame: frame, traits: traits, children: nodes)
  }
}
