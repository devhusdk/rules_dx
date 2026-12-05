package conformance

object PassTest {
  def main(_: Array[String]): Unit = {
    if (Greet.greet("world") != "hello world") {
      throw new AssertionError("passingCase")
    }
  }
}
