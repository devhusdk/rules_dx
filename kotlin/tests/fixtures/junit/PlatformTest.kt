package junit

import hello.Hello
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Test

/** Runs on the JUnit Platform without arguments. */
class PlatformTest {
    /** Test hello. */
    @Test
    fun testHello() {
        assertEquals("hello world", Hello.greeting("world"))
    }
}
