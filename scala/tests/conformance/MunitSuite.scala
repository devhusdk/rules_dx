package conformance

class MunitSuite extends munit.FunSuite {
  test("greets") {
    assertEquals(Greet.greet("world"), "hello world")
  }
}
