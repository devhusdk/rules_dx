package conformance

object FailTest {
  def main(_: Array[String]): Unit = {
    if (Greet.greet("world") != "goodbye world") {
      throw new AssertionError("failingCase")
    }
  }
}
