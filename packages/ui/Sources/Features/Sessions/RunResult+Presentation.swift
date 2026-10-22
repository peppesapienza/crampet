import CrampetDesignSystem
import CrampetExecution
import SwiftUI

extension RunResult.Status {
  var title: LocalizedStringKey {
    switch self {
    case .passed: "Passed"
    case .failed: "Failed"
    case .error: "Error"
    }
  }

  var tone: StatusTone {
    switch self {
    case .passed: .pass
    case .failed, .error: .fail
    }
  }
}
