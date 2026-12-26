package checks

import org.scalatest.flatspec.AnyFlatSpec

class GreetTest extends AnyFlatSpec {
  "Greet.greet" should "name the person" in {
    assert(Greet.greet("world").equals("hello world"))
  }
}
