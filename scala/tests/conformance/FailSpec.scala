package conformance

import org.scalatest.funsuite.AnyFunSuite

class FailSpec extends AnyFunSuite {
  test("failingCase") {
    assert(Greet.greet("world") == "goodbye world")
  }
}
