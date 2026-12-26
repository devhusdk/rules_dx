package checks

object LoudGreet {
  def greet(name: String): String = Loud.loud(s"hello $name")
}
