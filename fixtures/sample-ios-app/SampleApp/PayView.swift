//
//  PayView.swift
//  SampleApp
//
//  Created by Crampet contributors.
//

import SwiftUI

/// A long list: the single-use card row sits near the bottom, so reaching it needs scrolling.
struct PayView: View {
  private static let rowsAbove = [
    "Transfer", "Pay bill", "Top up", "Request money", "Split a bill", "Scheduled payments",
    "Direct debits", "Standing orders", "Payees", "International transfer", "Exchange currency",
    "Savings pots", "Round-ups", "Cashback", "Statements", "Spending insights", "Budgets",
    "Recurring payments", "Payment links", "QR payments", "Contactless limits", "Card controls",
    "Freeze card", "Replace card", "PIN reminder", "Wallet",
  ]
  private static let rowsBelow = ["Disputes", "Fees", "Limits"]

  var body: some View {
    NavigationStack {
      List {
        // Filler rows: deliberately no accessibilityIdentifier.
        ForEach(Self.rowsAbove, id: \.self) { Text($0) }
        // Deliberately no accessibilityIdentifier: found by label only.
        // Variant: drift-copy-change renames the row to "Virtual card".
        NavigationLink(
          LaunchOptions.current.variant == .driftCopyChange ? "Virtual card" : "Single-use card"
        ) {
          SingleUseCardView()
        }
        ForEach(Self.rowsBelow, id: \.self) { Text($0) }
      }
      .accessibilityIdentifier("tab.pay")
      .navigationTitle("Pay")
    }
  }
}
