package conformance

import utest._

object FailUtestTests extends TestSuite {
  val tests: Tests = Tests {
    test("failingCase") {
      Greet.greet("world") ==> "goodbye world"
    }
  }
}
