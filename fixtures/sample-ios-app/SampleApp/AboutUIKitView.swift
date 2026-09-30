//
//  AboutUIKitView.swift
//  SampleApp
//
//  Created by Crampet contributors.
//

import SwiftUI
import UIKit

/// A plain UIKit screen, to check the driver copes with UIKit accessibility.
struct AboutUIKitView: UIViewControllerRepresentable {
  func makeUIViewController(context: Context) -> AboutViewController {
    AboutViewController()
  }

  func updateUIViewController(_ viewController: AboutViewController, context: Context) {}
}

final class AboutViewController: UIViewController {
  private let label = UILabel()

  override func viewDidLoad() {
    super.viewDidLoad()
    // Variant: bug-crash-settings crashes when this screen opens.
    if LaunchOptions.current.variant == .bugCrashSettings {
      fatalError("bug-crash-settings")
    }
    view.backgroundColor = .systemBackground

    label.text = "Built with UIKit"
    label.font = .preferredFont(forTextStyle: .title2)
    label.accessibilityIdentifier = "uikit.label"

    var configuration = UIButton.Configuration.filled()
    configuration.title = "Tap me"
    let button = UIButton(
      configuration: configuration,
      primaryAction: UIAction { [weak self] _ in self?.label.text = "Tapped" })
    button.accessibilityIdentifier = "uikit.button"

    let stack = UIStackView(arrangedSubviews: [label, button])
    stack.axis = .vertical
    stack.alignment = .center
    stack.spacing = 24
    stack.translatesAutoresizingMaskIntoConstraints = false
    view.addSubview(stack)
    NSLayoutConstraint.activate([
      stack.centerXAnchor.constraint(equalTo: view.centerXAnchor),
      stack.centerYAnchor.constraint(equalTo: view.centerYAnchor),
    ])
  }
}
