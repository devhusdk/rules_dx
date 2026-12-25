package scala2_12

import org.scalatest.funsuite.AnyFunSuite

import scala.util.Properties

class VersionTest extends AnyFunSuite {
  test("runs on the Scala version of the target") {
    assert(Properties.versionNumberString.equals("2.12.21"))
  }
}
