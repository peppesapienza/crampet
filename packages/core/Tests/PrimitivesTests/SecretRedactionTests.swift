import CrampetPrimitives
import Testing

struct SecretRedactionTests {
  @Test func aValueIsShownByName() {
    #expect(
      "typed hunter2 into the field".redactingSecrets(["PASSWORD": "hunter2"])
        == "typed ${secrets.PASSWORD} into the field")
  }

  @Test func everyOccurrenceIsReplaced() {
    #expect(
      "1234, 1234 and 1234".redactingSecrets(["PIN": "1234"])
        == "${secrets.PIN}, ${secrets.PIN} and ${secrets.PIN}")
    #expect("12341234".redactingSecrets(["PIN": "1234"]) == "${secrets.PIN}${secrets.PIN}")
  }

  @Test func aSecretContainingAnotherIsReplacedWhole() {
    let secrets = ["PIN": "1234", "LONG_PIN": "12345", "TOKEN": "abc", "LONG_TOKEN": "xabcx"]
    #expect(
      "pin 1234 then 12345".redactingSecrets(secrets)
        == "pin ${secrets.PIN} then ${secrets.LONG_PIN}")
    #expect("xabcx abc".redactingSecrets(secrets) == "${secrets.LONG_TOKEN} ${secrets.TOKEN}")
  }

  @Test func overlappingValuesTakeTheEarlierOneAndLeaveTheRest() {
    // "abcd" and "cdef" overlap in "abcdef": the one that starts first wins, "ef" stays.
    #expect(
      "abcdef".redactingSecrets(["A": "abcd", "B": "cdef"]) == "${secrets.A}ef")
  }

  @Test func equalLengthValuesAreDecidedByName() {
    // Two secrets with the same value show the same name, whatever the dictionary's order.
    for _ in 0..<20 {
      #expect("same".redactingSecrets(["B": "same", "A": "same"]) == "${secrets.A}")
    }
  }

  @Test func aReplacementIsNeverRescanned() {
    // The first secret's placeholder contains the second's value.
    #expect("one".redactingSecrets(["ONE": "one", "OTHER": "ONE"]) == "${secrets.ONE}")
    #expect(
      "one ONE".redactingSecrets(["ONE": "one", "OTHER": "ONE"])
        == "${secrets.ONE} ${secrets.OTHER}")
  }

  @Test func emptyValuesAreSkipped() {
    #expect("unchanged".redactingSecrets(["EMPTY": ""]) == "unchanged")
    #expect("a1b".redactingSecrets(["EMPTY": "", "ONE": "1"]) == "a${secrets.ONE}b")
    #expect(SecretRedaction(["EMPTY": ""]).isEmpty)
  }

  @Test func nothingToRedactReturnsTheString() {
    #expect("hello".redactingSecrets([:]) == "hello")
    #expect("".redactingSecrets(["A": "x"]) == "")
    #expect(SecretRedaction.none.redacting("hello") == "hello")
    #expect(!SecretRedaction(["A": "x"]).isEmpty)
  }

  @Test func matchingIsExactAndCaseSensitive() {
    #expect("Hunter2 hunter2".redactingSecrets(["P": "hunter2"]) == "Hunter2 ${secrets.P}")
  }

  @Test func aTruncatedValueIsShownByNameToo() {
    let redaction = SecretRedaction(["LONG": "0123456789abcdefghij", "SHORT": "0123"])
      .matchingTruncations(after: 18, marker: "...")
    #expect(
      redaction.redacting("Type '0123456789abcdefgh...' into field")
        == "Type '${secrets.LONG}...' into field")
    // The whole value still wins, and a value no longer than the cut isn't matched twice.
    #expect(redaction.redacting("0123456789abcdefghij") == "${secrets.LONG}")
    #expect(redaction.redacting("0123...") == "${secrets.SHORT}...")
  }
}
