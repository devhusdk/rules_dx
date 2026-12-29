package consumer

import org.scalatest.funsuite.AnyFunSuite

class GreetTest extends AnyFunSuite {
  test("greets") {
    assert(Greet.hello("dx") == "Hello, dx")
  }
}
