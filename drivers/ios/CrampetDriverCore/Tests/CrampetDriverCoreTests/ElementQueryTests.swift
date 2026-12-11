import CrampetDriverCore
import Testing

struct ElementQueryTests {
  private func json(_ query: ElementQuery) throws -> String { try wireJSON(query) }
  private func decode(_ wire: String) throws -> ElementQuery {
    try decodeWire(ElementQuery.self, from: wire)
  }

  @Test func builderProducesTheWireShape() throws {
    #expect(try json(.identifier("details.close")) == #"{"identifier":"details.close"}"#)
    #expect(try json(.label("Pay").type(.button)) == #"{"elementType":"button","label":"Pay"}"#)
    #expect(try json(.text("Total")) == #"{"text":"Total"}"#)
    #expect(
      try json(.identifier("row").label("Single-use card").index(1))
        == #"{"identifier":"row","index":1,"label":"Single-use card"}"#)
  }

  @Test func modifiersReturnACopy() {
    let base = ElementQuery.label("Pay")
    let narrowed = base.type(.button).index(0)
    #expect(base.elementType == nil && base.index == nil)
    #expect(narrowed.label == "Pay" && narrowed.elementType == .button && narrowed.index == 0)
  }

  @Test func failableInitNeedsAnIdentityKey() {
    #expect(ElementQuery() == nil)
    #expect(ElementQuery(elementType: .button, index: 0) == nil)
    #expect(ElementQuery(elementType: .button, label: "Pay") == .label("Pay").type(.button))
    #expect(ElementQuery(text: "Total", index: 2) == .text("Total").index(2))
  }

  @Test(arguments: ["{}", #"{"index":3}"#, #"{"elementType":"button","index":0}"#])
  func decodingWithoutAnIdentityKeyThrows(wire: String) {
    #expect(throws: DecodingError.self) { try decode(wire) }
  }

  @Test func decodingWithAnIdentityKeySucceeds() throws {
    #expect(try decode(#"{"identifier":"x"}"#) == .identifier("x"))
    let query = ElementQuery.identifier("row").label("Card").text("Visa").type(.cell).index(1)
    #expect(try decode(json(query)) == query)
  }

  @Test func describesOnlyTheSetFilters() {
    #expect(
      ElementQuery.identifier("does.not.exist").description == #"identifier="does.not.exist""#)
    #expect(ElementQuery.label("Pay").type(.button).description == #"type=button label="Pay""#)
    #expect(
      ElementQuery.identifier("row").label("Card").index(1).description
        == #"identifier="row" label="Card" index=1"#)
  }
}
