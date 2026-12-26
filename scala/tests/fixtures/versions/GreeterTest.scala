package versions

import org.scalatest.flatspec.AnyFlatSpec

final class Greeter(name: String) {
  def greet(): String = "hello " + name
}

class GreeterTest extends AnyFlatSpec {
  "Greeter.greet" should "greet by name" in {
    assert(new Greeter("world").greet().equals("hello world"))
  }
}
