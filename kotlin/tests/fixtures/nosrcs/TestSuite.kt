// Seed Kotlin test run by a kotlin_test with no srcs of its own.
package nosrcs

import org.junit.Assert.assertEquals
import org.junit.Test

private const val EXPECTED = 42

/** All tests. */
class TestSuite {
    /** Test answer. */
    @Test
    fun testAnswer() {
        assertEquals(EXPECTED, Impl.ANSWER)
    }
}
