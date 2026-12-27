package conformance

class FailMunitSuite extends munit.FunSuite {
  test("failingCase") {
    assertEquals(Greet.greet("world"), "goodbye world")
  }
}
