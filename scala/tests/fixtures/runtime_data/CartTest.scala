package runtimedata

import org.scalatest.funsuite.AnyFunSuite

class CartTest extends AnyFunSuite {
  test("a file of runtime_deps opens by its path") {
    assert(Cart.read().equals("3 apples"))
  }
}
