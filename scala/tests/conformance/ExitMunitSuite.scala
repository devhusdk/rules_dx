package conformance

class ExitMunitSuite extends munit.FunSuite {
  test("failingCase") {
    assert(!sys.env.contains("EXIT_EARLY"))
  }

  test("exits") {
    if (sys.env.contains("EXIT_EARLY")) {
      System.exit(0)
    }
  }
}
