// Foreign Kotlin greeting implementation: adopted without upstream changes.
package greet

import java.util.Objects

/** Greet. */
object Greet {
    /** Greet. */
    fun greet(name: String): String = "hello " + Objects.requireNonNull(name)
}
