package conformance

class MunitSuite extends munit.FunSuite {
  test("greets") {
    assert(Greet.greet("world").equals("hello world"))
  }
}
