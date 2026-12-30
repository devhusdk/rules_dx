package demo

import org.junit.Assert.assertEquals
import org.junit.Test

/** Checks Greet. */
class GreetTest {
    /** Checks the greeting of one name. */
    @Test
    fun greets() {
        assertEquals("hello world", Greet.greeting("world"))
    }
}
