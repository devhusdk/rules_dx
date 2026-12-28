package conformance

import org.junit.Assert.assertEquals
import org.junit.Test

class FirstTest {
    @Test
    fun greets() {
        assertEquals("hello world", Greet.hello("world"))
    }
}
