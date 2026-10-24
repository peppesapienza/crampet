import CrampetDesignSystem
import CrampetEngine
import CrampetWorkspace
import SwiftUI

/// What this Mac has and lacks, one row per tool, each failure with what to do about it.
struct DoctorPanel: View {
  let doctor: DoctorModel

  var body: some View {
    Panel {
      VStack(alignment: .leading, spacing: Space.md) {
        HStack {
          Text("This Mac").font(.headline).foregroundStyle(.ink)
          verdict
          Spacer()
          if doctor.isChecking {
            Text("\(doctor.finished.count) of \(DoctorModel.Item.allCases.count)")
              .font(.caption)
              .foregroundStyle(.inkMuted)
              .monospacedDigit()
          }
          Button("Check Again", systemImage: "arrow.clockwise") {
            Task { await doctor.recheck() }
          }
          .buttonStyle(.crampet(.ghost))
          .controlSize(.small)
          .disabled(doctor.isChecking)
        }
        ScrollView {
          VStack(spacing: 0) {
            ForEach(DoctorModel.Item.allCases, id: \.self) { item in
              if let check = doctor.finished[item] {
                DoctorRow(check: check)
              } else {
                PendingDoctorRow(item: item)
              }
            }
          }
        }
      }
      .frame(maxHeight: .infinity, alignment: .topLeading)
    }
    .frame(width: 400)
  }

  @ViewBuilder private var verdict: some View {
    if let report = doctor.report {
      switch report.verdict {
      case .notReady: StatusBadge("Can't run flows", tone: .fail)
      case .readyForRuns: StatusBadge("Agents need fixes", tone: .attention)
      case .ready where report.hasWarnings: StatusBadge("Needs a look", tone: .attention)
      case .ready: StatusBadge("Ready", tone: .pass)
      }
    }
  }
}

/// A check that hasn't answered yet, with what it looks at.
private struct PendingDoctorRow: View {
  let item: DoctorModel.Item

  var body: some View {
    HStack(alignment: .top, spacing: Space.md) {
      ProgressView()
        .controlSize(.mini)
        .frame(width: Space.lg)
      VStack(alignment: .leading, spacing: Space.xs) {
        Text(item.title).foregroundStyle(.ink)
        Text(item.purpose).font(.callout).foregroundStyle(.inkMuted)
      }
      .frame(maxWidth: .infinity, alignment: .leading)
    }
    .padding(.vertical, Space.sm)
    .accessibilityElement(children: .combine)
  }
}

private struct DoctorRow: View {
  let check: DoctorReport.Check

  var body: some View {
    HStack(alignment: .top, spacing: Space.md) {
      StatusDot(check.status.tone)
        .padding(.top, Space.xs)
      VStack(alignment: .leading, spacing: Space.xs) {
        HStack(spacing: Space.sm) {
          Text(check.item.title).foregroundStyle(.ink)
          if check.item.requirement == .agents {
            Text("agents only").font(.caption).foregroundStyle(.inkSubtle)
          }
        }
        Text(check.summary)
          .font(.callout)
          .foregroundStyle(check.status == .failed ? .fail : .inkMuted)
          .textSelection(.enabled)
        if let hint = check.hint {
          Text(hint)
            .font(.callout)
            .foregroundStyle(.ink)
            .textSelection(.enabled)
        }
      }
      .frame(maxWidth: .infinity, alignment: .leading)
    }
    .padding(.vertical, Space.sm)
    .accessibilityElement(children: .combine)
  }
}

extension DoctorReport.Check.Status {
  fileprivate var tone: StatusTone {
    switch self {
    case .passed: .pass
    case .warned: .attention
    case .failed: .fail
    case .skipped: .neutral
    }
  }
}
