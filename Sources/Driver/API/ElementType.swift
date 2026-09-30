/// The driver's native element type: `XCUIElement.ElementType` names on iOS, and class names
/// (e.g. `android.widget.Button`) from the future Android driver. An open set, so an unknown value
/// decodes fine and a new Xcode or another platform can't break snapshot decoding. Encoded as a
/// plain JSON string. Platform-neutral code never sees this type: device adapters normalise it to
/// `Device.Role` (docs/05-device-layer.md).
public struct ElementType: RawRepresentable, Hashable, Codable, Sendable,
  ExpressibleByStringLiteral, CustomStringConvertible
{
  public let rawValue: String

  public init(rawValue: String) {
    self.rawValue = rawValue
  }

  public init(stringLiteral value: String) {
    self.init(rawValue: value)
  }

  public init(from decoder: any Decoder) throws {
    self.init(rawValue: try decoder.singleValueContainer().decode(String.self))
  }

  public func encode(to encoder: any Encoder) throws {
    var container = encoder.singleValueContainer()
    try container.encode(rawValue)
  }

  public var description: String { rawValue }
}

// The iOS vocabulary: `XCUIElement.ElementType` case names, as the iOS driver reports them.
extension ElementType {
  public static let any: ElementType = "any"
  public static let other: ElementType = "other"
  public static let application: ElementType = "application"
  public static let group: ElementType = "group"
  public static let window: ElementType = "window"
  public static let sheet: ElementType = "sheet"
  public static let drawer: ElementType = "drawer"
  public static let alert: ElementType = "alert"
  public static let dialog: ElementType = "dialog"
  public static let button: ElementType = "button"
  public static let radioButton: ElementType = "radioButton"
  public static let radioGroup: ElementType = "radioGroup"
  public static let checkBox: ElementType = "checkBox"
  public static let disclosureTriangle: ElementType = "disclosureTriangle"
  public static let popUpButton: ElementType = "popUpButton"
  public static let comboBox: ElementType = "comboBox"
  public static let menuButton: ElementType = "menuButton"
  public static let toolbarButton: ElementType = "toolbarButton"
  public static let popover: ElementType = "popover"
  public static let keyboard: ElementType = "keyboard"
  public static let key: ElementType = "key"
  public static let navigationBar: ElementType = "navigationBar"
  public static let tabBar: ElementType = "tabBar"
  public static let tabGroup: ElementType = "tabGroup"
  public static let toolbar: ElementType = "toolbar"
  public static let statusBar: ElementType = "statusBar"
  public static let table: ElementType = "table"
  public static let tableRow: ElementType = "tableRow"
  public static let tableColumn: ElementType = "tableColumn"
  public static let outline: ElementType = "outline"
  public static let outlineRow: ElementType = "outlineRow"
  public static let browser: ElementType = "browser"
  public static let collectionView: ElementType = "collectionView"
  public static let slider: ElementType = "slider"
  public static let pageIndicator: ElementType = "pageIndicator"
  public static let progressIndicator: ElementType = "progressIndicator"
  public static let activityIndicator: ElementType = "activityIndicator"
  public static let segmentedControl: ElementType = "segmentedControl"
  public static let picker: ElementType = "picker"
  public static let pickerWheel: ElementType = "pickerWheel"
  public static let `switch`: ElementType = "switch"
  public static let toggle: ElementType = "toggle"
  public static let link: ElementType = "link"
  public static let image: ElementType = "image"
  public static let icon: ElementType = "icon"
  public static let searchField: ElementType = "searchField"
  public static let scrollView: ElementType = "scrollView"
  public static let scrollBar: ElementType = "scrollBar"
  public static let staticText: ElementType = "staticText"
  public static let textField: ElementType = "textField"
  public static let secureTextField: ElementType = "secureTextField"
  public static let datePicker: ElementType = "datePicker"
  public static let textView: ElementType = "textView"
  public static let menu: ElementType = "menu"
  public static let menuItem: ElementType = "menuItem"
  public static let menuBar: ElementType = "menuBar"
  public static let menuBarItem: ElementType = "menuBarItem"
  public static let map: ElementType = "map"
  public static let webView: ElementType = "webView"
  public static let incrementArrow: ElementType = "incrementArrow"
  public static let decrementArrow: ElementType = "decrementArrow"
  public static let timeline: ElementType = "timeline"
  public static let ratingIndicator: ElementType = "ratingIndicator"
  public static let valueIndicator: ElementType = "valueIndicator"
  public static let splitGroup: ElementType = "splitGroup"
  public static let splitter: ElementType = "splitter"
  public static let relevanceIndicator: ElementType = "relevanceIndicator"
  public static let colorWell: ElementType = "colorWell"
  public static let helpTag: ElementType = "helpTag"
  public static let matte: ElementType = "matte"
  public static let dockItem: ElementType = "dockItem"
  public static let ruler: ElementType = "ruler"
  public static let rulerMarker: ElementType = "rulerMarker"
  public static let grid: ElementType = "grid"
  public static let levelIndicator: ElementType = "levelIndicator"
  public static let cell: ElementType = "cell"
  public static let layoutArea: ElementType = "layoutArea"
  public static let layoutItem: ElementType = "layoutItem"
  public static let handle: ElementType = "handle"
  public static let stepper: ElementType = "stepper"
  public static let tab: ElementType = "tab"
  public static let touchBar: ElementType = "touchBar"
  public static let statusItem: ElementType = "statusItem"
}
