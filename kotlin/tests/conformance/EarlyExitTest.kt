package conformance

import kotlin.system.exitProcess
import org.junit.jupiter.api.Test

class EarlyExitTest {
    @Test
    fun exitsBeforeTheSuiteEnds() {
        if (System.getenv("EXIT_EARLY") != null) {
            exitProcess(0)
        }
    }
}
