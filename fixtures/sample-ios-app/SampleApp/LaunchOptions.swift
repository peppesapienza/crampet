//
//  LaunchOptions.swift
//  SampleApp
//
//  Created by Crampet contributors.
//

import Foundation

/// A drift or bug variant of the app, selected with `-crampetVariant <name>`.
///
/// Drift variants change the UI but keep the journey working (a healer should adapt).
/// Bug variants are real regressions (a healer must not paper over them).
enum Variant: String, CaseIterable {
  case baseline
  // Drift variants
  case driftRenamedIds = "drift-renamed-ids"
  case driftMovedButton = "drift-moved-button"
  case driftInterstitial = "drift-interstitial"
  case driftCopyChange = "drift-copy-change"
  // Bug variants
  case bugGenerateNoop = "bug-generate-noop"
  case bugWrongNumber = "bug-wrong-number"
  case bugCrashSettings = "bug-crash-settings"
}

/// Launch arguments, read once at launch.
struct LaunchOptions {
  /// `-crampetTestMode`: skip the OTP step after sign-in.
  let testMode: Bool
  /// `-crampetSkipLogin`: start already signed in.
  let skipLogin: Bool
  /// `-crampetDisableAnimations`: turn UIKit animations off, so tests don't wait for them.
  let disableAnimations: Bool
  /// `-crampetVariant <name>`: defaults to `baseline`.
  let variant: Variant

  static let current = LaunchOptions(arguments: ProcessInfo.processInfo.arguments)

  init(arguments: [String]) {
    testMode = arguments.contains("-crampetTestMode")
    skipLogin = arguments.contains("-crampetSkipLogin")
    disableAnimations = arguments.contains("-crampetDisableAnimations")
    guard let flag = arguments.firstIndex(of: "-crampetVariant") else {
      variant = .baseline
      return
    }
    let name = arguments.indices.contains(flag + 1) ? arguments[flag + 1] : ""
    guard let parsed = Variant(rawValue: name) else {
      // Fail loudly: silently running baseline would make an eval pass for the wrong reason.
      let valid = Variant.allCases.map(\.rawValue).joined(separator: ", ")
      fatalError("Unknown -crampetVariant '\(name)'. Valid: \(valid)")
    }
    variant = parsed
  }
}
