package conformance

class ExitMunitSuite extends munit.FunSuite {
  test("failingCase") {
    assert(sys.env.get("EXIT_EARLY").isEmpty)
  }

  test("exits") {
    if (sys.env.contains("EXIT_EARLY")) {
      System.exit(0)
    }
  }
}
