//
//  SingleUseCardView.swift
//  SampleApp
//
//  Created by Crampet contributors.
//

import SwiftUI

/// Generates a single-use card. Stresses an optional explainer, a slow async action, a delayed
/// toast that covers the "Done" button (the wrong-target test), and an in-app alert that confirms
/// deleting the card.
struct SingleUseCardView: View {
  private enum Phase {
    case idle
    case generating
    case generated
    case deleted
  }

  @Environment(AppState.self) private var appState
  @Environment(\.dismiss) private var dismiss
  @State private var phase = Phase.idle
  @State private var showExplainer = false
  @State private var showToast = false
  @State private var confirmDelete = false

  private let variant = LaunchOptions.current.variant

  var body: some View {
    content
      .padding()
      .frame(maxWidth: .infinity, maxHeight: .infinity)
      .navigationTitle("Single-use card")
      .toolbar {
        // Variant: drift-moved-button moves "Generate card" to the navigation bar.
        if variant == .driftMovedButton && phase == .idle {
          ToolbarItem(placement: .topBarTrailing) { generateButton }
        }
      }
      .onAppear {
        if !appState.hasSeenCardExplainer {
          appState.hasSeenCardExplainer = true
          showExplainer = true
        }
      }
      .sheet(isPresented: $showExplainer) {
        CardExplainerView()
      }
      .alert("Delete card?", isPresented: $confirmDelete) {
        Button("Delete", role: .destructive) {
          phase = .deleted
        }
        .accessibilityIdentifier("suc.deleteConfirm")
        Button("Cancel", role: .cancel) {}
          .accessibilityIdentifier("suc.deleteCancel")
      } message: {
        Text("The card number stops working right away.")
      }
  }

  @ViewBuilder private var content: some View {
    switch phase {
    case .idle:
      VStack(spacing: 16) {
        Text("Create a card number that works for one purchase only.")
          .multilineTextAlignment(.center)
        if variant != .driftMovedButton {
          generateButton
            .buttonStyle(.borderedProminent)
            .controlSize(.large)
        }
      }
    case .generating:
      ProgressView("Generating card…")
    case .generated:
      VStack(spacing: 16) {
        Spacer()
        CardFaceView(
          // Variant: bug-wrong-number shows the wrong last four digits.
          number: variant == .bugWrongNumber ? "•••• •••• •••• 0000" : "•••• •••• •••• 4242")
        Button("Delete card", role: .destructive) {
          confirmDelete = true
        }
        .accessibilityIdentifier("suc.delete")
        Spacer()
        // The toast is a sibling drawn over "Done" (same centre, taller), so it covers it on any
        // screen size and swallows taps aimed at it.
        ZStack {
          Button {
            dismiss()
          } label: {
            Text("Done").frame(maxWidth: .infinity)
          }
          .buttonStyle(.borderedProminent)
          .controlSize(.large)
          .accessibilityIdentifier("suc.done")
          if showToast {
            ToastView(message: "Card created")
              .transition(.opacity)
          }
        }
      }
      .task {
        // 0.5 s after the card appears, the toast covers "Done" for 3 s.
        try? await Task.sleep(for: .milliseconds(500))
        withAnimation { showToast = true }
        try? await Task.sleep(for: .seconds(3))
        withAnimation { showToast = false }
      }
    case .deleted:
      Text("Card deleted")
        .font(.headline)
        .accessibilityIdentifier("suc.deleted")
    }
  }

  private var generateButton: some View {
    // Variant: drift-copy-change relabels the button "Create card".
    Button(variant == .driftCopyChange ? "Create card" : "Generate card") {
      generate()
    }
    // Variant: drift-renamed-ids renames suc.generate to suc.create.
    .accessibilityIdentifier(variant == .driftRenamedIds ? "suc.create" : "suc.generate")
  }

  private func generate() {
    // Variant: bug-generate-noop makes the button do nothing.
    if variant == .bugGenerateNoop { return }
    phase = .generating
    Task {
      try? await Task.sleep(for: .seconds(2))
      phase = .generated
    }
  }
}

private struct CardFaceView: View {
  let number: String

  var body: some View {
    VStack(alignment: .leading, spacing: 24) {
      Text("Single-use")
        .font(.headline)
      Text(number)
        .font(.title2.monospaced())
        .accessibilityIdentifier("suc.cardNumber")
    }
    .foregroundStyle(.white)
    .padding(24)
    .frame(maxWidth: .infinity, alignment: .leading)
    .background(.indigo.gradient, in: .rect(cornerRadius: 16))
  }
}
