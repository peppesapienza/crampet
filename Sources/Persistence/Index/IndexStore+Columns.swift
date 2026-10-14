import Foundation
import GRDB

// How the index stores values the schema's conventions cover (IndexStore+Schema.swift).

extension Date {
  /// Seconds since Foundation's reference date: the `Date`'s own value, so it round-trips exactly
  /// and sorts by time.
  var indexColumn: Double { timeIntervalSinceReferenceDate }

  init(indexColumn: Double) {
    self.init(timeIntervalSinceReferenceDate: indexColumn)
  }
}

extension Duration {
  /// The duration as the index keeps it: whole milliseconds.
  var indexPrecision: Duration { .milliseconds(milliseconds) }
}

extension Row {
  func date(_ column: String) throws -> Date {
    Date(indexColumn: try decode(forColumn: column))
  }

  func dateIfPresent(_ column: String) throws -> Date? {
    try decode(Double?.self, forColumn: column).map(Date.init(indexColumn:))
  }
}
