import Foundation

/// A complete request, body included.
public struct HTTPRequest: Sendable {
  public let method: String
  /// The request target without its query string, e.g. `/v1/health`.
  public let path: String
  /// Keys are lowercased; repeated headers are joined with ", ".
  public let headers: [String: String]
  public let body: Data

  public init(method: String, path: String, headers: [String: String] = [:], body: Data = Data()) {
    self.method = method
    self.path = path
    self.headers = Dictionary(headers.map { ($0.key.lowercased(), $0.value) }) { $0 + ", " + $1 }
    self.body = body
  }
}

public struct HTTPResponse: Sendable {
  public let status: Int
  /// Sent as given. The server sets `Content-Length` and `Connection` itself.
  public let headers: [String: String]
  public let body: Data

  public init(status: Int, headers: [String: String] = [:], body: Data = Data()) {
    self.status = status
    self.headers = headers
    self.body = body
  }
}
