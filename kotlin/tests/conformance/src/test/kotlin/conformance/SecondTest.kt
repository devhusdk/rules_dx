package conformance

import org.junit.Assert.assertEquals
import org.junit.Test

class SecondTest {
    @Test
    fun greets() {
        assertEquals("goodbye world", Greet.hello("world"))
    }
}
