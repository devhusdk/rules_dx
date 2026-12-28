// Foreign Kotlin guava helper: one pinned module dep (guava 32.0.1-jre).
package greet

import com.google.common.collect.ImmutableList

/** Guava. */
object Guava {
    /** Join. */
    fun join(): String = ImmutableList.of("hello", "world").joinToString(",")
}
