package conformance

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Test

class FailJupiterTest {
  @Test
  def failingCase(): Unit = assertEquals("goodbye world", Greet.greet("world"))
}
