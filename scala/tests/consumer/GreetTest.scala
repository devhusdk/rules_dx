package consumer

object GreetTest {
  def main(_: Array[String]): Unit = {
    if (Greet.hello("dx") != "Hello, dx") sys.exit(1)
  }
}
