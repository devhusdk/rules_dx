package conformance

import utest._

object UtestTests extends TestSuite {
  val tests: Tests = Tests {
    test("greets") {
      Greet.greet("world") ==> "hello world"
    }
  }
}
