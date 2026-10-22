import CrampetDesignSystem
import CrampetEngine
import CrampetWorkspace
import SwiftUI

/// What this Mac has and lacks, one row per tool, each failure with what to do about it.
struct DoctorPanel: View {
  let doctor: DoctorModel

  var body: some View {
    VStack(alignment: .leading, spacing: Space.md) {
      HStack {
        Text("This Mac").font(.headline).foregroundStyle(.ink)
        verdict
        Spacer()
        Button("Check Again", systemImage: "arrow.clockwise") {
          Task { await doctor.recheck() }
        }
        .buttonStyle(.crampet(.ghost))
        .controlSize(.small)
        .disabled(isChecking)
      }
      switch doctor.phase {
      case .idle, .checking:
        VStack(spacing: Space.md) {
          ProgressView()
          Text(
            """
            Checking Xcode, simulators, the driver and Claude Code. The first check builds the \
            driver, which takes a moment.
            """
          )
          .font(.caption)
          .foregroundStyle(.inkMuted)
          .multilineTextAlignment(.center)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
      case .checked(let report):
        ScrollView {
          VStack(spacing: 0) {
            ForEach(report.checks, id: \.item) { check in
              DoctorRow(check: check)
            }
          }
        }
      }
    }
    .padding(Space.lg)
    .frame(width: 400, alignment: .topLeading)
    .frame(maxHeight: .infinity, alignment: .topLeading)
    .background(
      .surface, in: RoundedRectangle(cornerRadius: Radius.panel, style: .continuous)
    )
    .overlay {
      RoundedRectangle(cornerRadius: Radius.panel, style: .continuous)
        .strokeBorder(.hairline, lineWidth: Stroke.hairline)
    }
  }

  private var isChecking: Bool {
    switch doctor.phase {
    case .idle, .checking: true
    case .checked: false
    }
  }

  @ViewBuilder private var verdict: some View {
    if let report = doctor.report {
      if !report.canRun {
        StatusBadge("Can't run flows", tone: .fail)
      } else if !report.allPassed || report.hasWarnings {
        StatusBadge("Needs a look", tone: .attention)
      } else {
        StatusBadge("Ready", tone: .pass)
      }
    }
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
