import CrampetAgentTools
import Foundation
import MCP

#if canImport(FoundationNetworking)
  import FoundationNetworking
#endif

extension Client {
  /// An MCP SDK client, initialized against `endpoint` with its bearer token.
  static func connected(to endpoint: ToolEndpoint) async throws -> Client {
    let transport = HTTPClientTransport(endpoint: endpoint.url, streaming: false) { request in
      var request = request
      request.setValue("Bearer \(endpoint.token)", forHTTPHeaderField: "Authorization")
      return request
    }
    let client = Client(name: "test", version: "1")
    _ = try await client.connect(transport: transport)
    return client
  }
}

extension Tool.Content {
  var text: String? {
    if case .text(let text, _, _) = self { text } else { nil }
  }
}

extension Array where Element == Tool.Content {
  var text: String { compactMap(\.text).joined(separator: "\n") }

  /// The base64 data of the images, with their MIME types.
  var images: [(data: String, mimeType: String)] {
    compactMap {
      if case .image(let data, let mimeType, _, _) = $0 { (data, mimeType) } else { nil }
    }
  }
}
