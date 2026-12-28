package aparttest

import org.scalatest.funsuite.AnyFunSuite

class ClockSpec extends AnyFunSuite {
  test("newline") {
    assert(SpecUtil.newline == "\n")
  }
}
