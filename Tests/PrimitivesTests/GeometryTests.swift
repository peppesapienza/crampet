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
}
