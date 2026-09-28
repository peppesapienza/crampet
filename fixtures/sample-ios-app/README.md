# SampleApp (iOS fixture)

A SwiftUI app that driver spikes, contract tests and evals run against. It is not a product; its screens exist to
exercise the hard cases of UI automation.

Today it is a skeleton: a tab bar with Home, Pay and Settings placeholders (`tab.home`, `tab.pay`, `tab.settings`).
Roadmap S0 adds: login with a `-crampetTestMode` bypass, a scrolling list with a single-use card, a sheet, a system
permission prompt, a delayed toast overlay, a UIKit screen, a web view, and drift/bug variants behind a build flag.

Build: `xcodebuild -project fixtures/sample-ios-app/SampleApp.xcodeproj -scheme SampleApp -destination 'generic/platform=iOS Simulator' build`.
See [docs/10-roadmap.md](../../docs/10-roadmap.md) (M0, S0).
