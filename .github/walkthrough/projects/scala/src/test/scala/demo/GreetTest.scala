package demo

import org.scalatest.flatspec.AnyFlatSpec

/** Checks Greet. */
class GreetTest extends AnyFlatSpec {
  "Greet.greet" should "greet by name" in {
    assert(Greet.greet("world").equals("hello world"))
  }
}
