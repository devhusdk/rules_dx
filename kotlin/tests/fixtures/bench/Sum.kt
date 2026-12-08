package bench

import org.openjdk.jmh.annotations.Benchmark

/** Sum. */
open class Sum {
    /** Sum. */
    @Benchmark
    open fun total(): Long {
        var total = 0L
        for (i in 0 until COUNT) {
            total += i
        }
        return total
    }

    private companion object {
        const val COUNT = 1000
    }
}
