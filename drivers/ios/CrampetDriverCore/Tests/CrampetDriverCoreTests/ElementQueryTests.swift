import CrampetDriverCore
import Testing

struct ElementQueryTests {
  private func json(_ query: ElementQuery) throws -> String { try wireJSON(query) }
  private func decode(_ wire: String) throws -> ElementQuery {
    try decodeWire(ElementQuery.self, from: wire)
  }

  @Test func aQueryBuilderProducesTheWireShape() throws {
    // When / Then the builders produce the wire shape
    #expect(try json(.identifier("details.close")) == #"{"identifier":"details.close"}"#)
    #expect(try json(.label("Pay").type(.button)) == #"{"elementType":"button","label":"Pay"}"#)
    #expect(try json(.text("Total")) == #"{"text":"Total"}"#)
    #expect(
      try json(.identifier("row").label("Single-use card").index(1))
        == #"{"identifier":"row","index":1,"label":"Single-use card"}"#)
  }

  @Test func aModifierReturnsACopyAndLeavesTheBaseAlone() {
    // Given a base query
    let base = ElementQuery.label("Pay")

    // When it is narrowed by a type and an index
    let narrowed = base.type(.button).index(0)

    // Then the base is unchanged and the copy has the filters
    #expect(base.elementType == nil && base.index == nil)
    #expect(narrowed.label == "Pay" && narrowed.elementType == .button && narrowed.index == 0)
  }

  @Test func theFailableInitNeedsAnIdentityKey() {
    // When / Then an identity key is needed to build one
    #expect(ElementQuery() == nil)
    #expect(ElementQuery(elementType: .button, index: 0) == nil)
    #expect(ElementQuery(elementType: .button, label: "Pay") == .label("Pay").type(.button))
    #expect(ElementQuery(text: "Total", index: 2) == .text("Total").index(2))
  }

  @Test(arguments: ["{}", #"{"index":3}"#, #"{"elementType":"button","index":0}"#])
  func decodingAQueryWithoutAnIdentityKeyThrows(wire: String) {
    // When / Then a query without an identity key is refused
    #expect(throws: DecodingError.self) { try decode(wire) }
  }

  @Test func decodingAQueryWithAnIdentityKeySucceedsAndRoundTrips() throws {
    // Given a query with every filter set
    let query = ElementQuery.identifier("row").label("Card").text("Visa").type(.cell).index(1)

    // When / Then it round-trips, and an identity-only one decodes
    #expect(try decode(#"{"identifier":"x"}"#) == .identifier("x"))
    #expect(try decode(json(query)) == query)
  }
}
