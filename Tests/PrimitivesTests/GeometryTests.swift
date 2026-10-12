import CrampetPrimitives
import Testing

struct GeometryTests {
  @Test func intersectionIsTheOverlap() {
    let screen = Rect(x: 0, y: 0, width: 400, height: 800)
    #expect(
      Rect(x: -10, y: 700, width: 100, height: 300).intersection(screen)
        == Rect(x: 0, y: 700, width: 90, height: 100))
    #expect(Rect(x: 0, y: 800, width: 100, height: 10).intersection(screen) == nil)
    #expect(Rect(x: 10, y: 10, width: 0, height: 50).intersection(screen) == nil)
  }

  @Test func rectDescriptionRoundsToATenthOfAPoint() {
    let rect = Rect(x: 152.66666, y: 498.33333, width: 96.66666, height: 20.33333)
    #expect(rect.description == "(152.7, 498.3, 96.7×20.3)")
  }
}
