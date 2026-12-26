package checks

import java.nio.charset.StandardCharsets

object GreetFuzz {
  def fuzzerTestOneInput(data: Array[Byte]): Unit = {
    val name = new String(data, StandardCharsets.UTF_8)
    require(Greet.greet(name).endsWith(name), "the greeting lost the name")
  }
}
