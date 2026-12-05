package bench

import org.openjdk.jmh.annotations.Benchmark

/** Sum. */
open class Sum {
    private companion object {
        const val COUNT = 1000
    }

    /** Sum. */
    @Benchmark
    open fun sum(): Long {
        var total = 0L
        for (i in 0 until COUNT) {
            total += i
        }
        return total
    }
}
