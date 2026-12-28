package conformance

import org.scalatest.funsuite.AnyFunSuite

class ExitSpec extends AnyFunSuite {
  test("failingCase") {
    assert(Greet.greet("world") == "goodbye world")
  }

  test("exits") {
    System.exit(0)
  }
}
