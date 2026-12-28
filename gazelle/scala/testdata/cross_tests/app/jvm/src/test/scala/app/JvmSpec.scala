package apptest

import apptest.SpecUtil._
import org.scalatest.funsuite.AnyFunSuite

class JvmSpec extends AnyFunSuite {
  test("newline") {
    assert(JvmChecks.config.line == newline)
  }
}
