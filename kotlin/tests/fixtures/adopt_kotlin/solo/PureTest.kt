// Foreign Kotlin test: handwritten owner of the test-owned source.
package solo

import org.junit.Assert.assertEquals
import org.junit.Test

/** Pure test. */
class PureTest {
    /** Test pure. */
    @Test
    fun testPure() {
        assertEquals("hello world", Pure.greeting("world"))
    }
}
