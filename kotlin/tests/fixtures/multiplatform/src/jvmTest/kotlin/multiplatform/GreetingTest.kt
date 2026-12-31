package multiplatform

import org.junit.Assert.assertEquals
import org.junit.Test

/** Runs the common code with the JVM declarations. */
class GreetingTest {
    /** The common function reaches the JVM class. */
    @Test
    fun greetsFromTheJvm() {
        assertEquals("Hello from the JVM", greeting())
    }
}
