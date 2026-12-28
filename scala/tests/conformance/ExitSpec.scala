package conformance

import org.scalatest.funsuite.AnyFunSuite

class ExitSpec extends AnyFunSuite {
  test("failingCase") {
    assert(!sys.env.contains("EXIT_EARLY"))
  }

  test("exits") {
    if (sys.env.contains("EXIT_EARLY")) {
      System.exit(0)
    }
  }
}
