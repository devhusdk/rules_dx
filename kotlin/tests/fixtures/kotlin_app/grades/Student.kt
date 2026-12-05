package grades

import com.google.common.base.Preconditions.checkArgument

/** One student and their scores. */
data class Student(
    /** Name. */
    val name: String,
    /** Scores. */
    val scores: List<Int>,
) {
    init {
        checkArgument(name.isNotBlank(), "name is blank")
        checkArgument(scores.isNotEmpty(), "scores must not be empty")
    }

    private companion object {
        const val ROUNDING_SCALE = 20
    }

    /** Returns the average in tenths of a point, rounded half up. */
    fun averageTenths(): Int {
        val n = scores.size
        return (scores.sum() * ROUNDING_SCALE + n) / (2 * n)
    }
}
