import CrampetDevice
import CrampetDriver
import CrampetPrimitives

extension Role {
  /// The role of an `XCUIElement.ElementType` (docs/device-layer/snapshot-normalisation.md). Context-dependent
  /// roles (a button in a tab bar is a `tab`) are set by `Snapshot(_:generation:appID:takenAt:)`.
  init(_ elementType: ElementType) {
    self = Self.byElementType[elementType] ?? .unknown
  }

  private static let byElementType: [ElementType: Role] = [
    .button: .button, .toolbarButton: .button, .menuItem: .button, .incrementArrow: .button,
    .decrementArrow: .button, .key: .button,
    .menuButton: .menuButton, .popUpButton: .menuButton,
    .disclosureTriangle: .disclosure,
    .radioButton: .radio,
    .checkBox: .checkbox,
    .link: .link,
    .tab: .tab,
    .switch: .switch, .toggle: .switch,
    .slider: .slider,
    .stepper: .stepper,
    .picker: .picker, .pickerWheel: .picker, .datePicker: .picker, .comboBox: .picker,
    .segmentedControl: .segmentedControl, .radioGroup: .segmentedControl,
    .textField: .textField,
    .secureTextField: .secureTextField,
    .searchField: .searchField,
    .textView: .textView,
    .staticText: .staticText,
    .image: .image, .icon: .image,
    .table: .list, .collectionView: .list, .outline: .list, .grid: .list,
    .cell: .cell, .tableRow: .cell, .outlineRow: .cell,
    .scrollView: .scrollView,
    .scrollBar: .scrollBar,
    .webView: .webView, .browser: .webView,
    .navigationBar: .navigationBar,
    .tabBar: .tabBar, .tabGroup: .tabBar,
    .toolbar: .toolbar,
    .alert: .alert, .dialog: .alert,
    .sheet: .sheet, .popover: .sheet, .drawer: .sheet,
    .keyboard: .keyboard,
    .progressIndicator: .indicator, .activityIndicator: .indicator, .pageIndicator: .indicator,
    .levelIndicator: .indicator, .ratingIndicator: .indicator, .valueIndicator: .indicator,
    .other: .container, .group: .container, .layoutArea: .container, .layoutItem: .container,
    .splitGroup: .container, .statusBar: .container, .matte: .container, .map: .container,
    .window: .window,
    .application: .application,
  ]
}
