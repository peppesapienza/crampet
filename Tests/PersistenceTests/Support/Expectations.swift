import CrampetPrimitives
import Testing

/// Expects `body` to throw a `CrampetError` with `code`.
func expectCode(
  _ code: CrampetError.Code, sourceLocation: SourceLocation = #_sourceLocation,
  _ body: () async throws -> Void
) async {
  let error = await #expect(throws: CrampetError.self, sourceLocation: sourceLocation) {
    try await body()
  }
  #expect(error?.code == code, sourceLocation: sourceLocation)
}
