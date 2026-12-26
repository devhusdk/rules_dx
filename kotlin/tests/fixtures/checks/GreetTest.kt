package checks

import org.junit.Assert.assertEquals
import org.junit.Test

/** Tests the greeting. */
class GreetTest {
    /** The greeting names the person. */
    @Test
    fun namesThePerson() {
        assertEquals("hello world", Greet.hello("world"))
    }
}
