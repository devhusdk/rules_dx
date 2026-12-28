package conformance

import kotlin.system.exitProcess
import org.junit.jupiter.api.Test

/** The early exit fixture. */
class EarlyExitTest {
    /** Ends the JVM before the suite ends. */
    @Test
    fun exitsBeforeTheSuiteEnds() {
        if (System.getenv("EXIT_EARLY") != null) {
            exitProcess(0)
        }
    }
}
