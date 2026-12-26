package checks

import org.openjdk.jmh.annotations.Benchmark

/** Measures the greeting. */
open class GreetBench {
    /** Greets once. */
    @Benchmark open fun greet(): String = Greet.hello("world")
}
