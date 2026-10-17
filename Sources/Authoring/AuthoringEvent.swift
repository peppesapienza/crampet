import CrampetFlows
import CrampetPrimitives

/// What an authoring session's transitions record, in order; a state change comes after the
/// facts that caused it. Engine writes them to the session's event log in its own types (#34).
public enum AuthoringEvent: Hashable, Sendable {
  case started(intent: String)
  case stateChanged(AuthoringSession.State)
  case planProposed(Plan)
  case planEdited(Plan)
  case planRevisionRequested(feedback: String)
  case planApproved(Plan)
  case questionAsked(String)
  case questionAnswered(String)
  case explorationFinished(ExplorationReport)
  case recordingRejected(feedback: String)
  case recordingApproved
  /// `attempt` counts from 1.
  case draftSynthesized(Flow, attempt: Int)
  case verificationPassed
  case verificationFailed(CrampetError, attempt: Int)
  case flowSaved(FlowID)
  case failed(CrampetError)
}
