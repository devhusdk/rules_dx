package conformance

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Test

class JupiterTest {
  @Test
  def greets(): Unit = assertEquals("hello world", Greet.greet("world"))
}
