package conformance

import java.io.InputStream
import java.math.BigDecimal

/** Uses types of the JDK and declarations of the Kotlin standard library. */
object Resources {
    /** Opens [name] beside this class. */
    fun open(name: String): InputStream =
        Resources::class.java.getResourceAsStream(name) ?: error("no resource $name")

    /** Reads a whole number. */
    fun whole(text: String): Int {
        val value =
            try {
                BigDecimal(text).intValueExact()
            } catch (e: ArithmeticException) {
                throw IllegalArgumentException("not a whole number", e)
            }
        return value + 1
    }
}
