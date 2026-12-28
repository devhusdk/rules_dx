package conformance

class ExitMunitSuite extends munit.FunSuite {
  test("failingCase") {
    assert(Greet.greet("world").equals("goodbye world"))
  }

  test("exits") {
    System.exit(0)
  }
}
