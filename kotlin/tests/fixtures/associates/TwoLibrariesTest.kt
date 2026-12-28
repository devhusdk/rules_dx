package fixtures.associates

import org.junit.Assert.assertEquals
import org.junit.Test

/** Uses internal members of two libraries. */
class TwoLibrariesTest {
    /** Reads both. */
    @Test
    fun readsBoth() {
        assertEquals(SECRET, Vault(SECRET).open())
    }
}
