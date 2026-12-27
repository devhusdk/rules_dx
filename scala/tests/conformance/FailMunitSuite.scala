package conformance

class FailMunitSuite extends munit.FunSuite {
  test("failingCase") {
    assert(Greet.greet("world").equals("goodbye world"))
  }
}
