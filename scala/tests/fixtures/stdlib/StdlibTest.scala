package stdlib

import org.scalatest.funsuite.AnyFunSuite

class StdlibTest extends AnyFunSuite {
  test("a dependency that brings scala-library needs no scala-library dep") {
    assert(Carrier.name().equals("carrier"))
  }
}
