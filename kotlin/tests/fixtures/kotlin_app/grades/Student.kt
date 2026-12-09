package grades

import com.google.common.base.Preconditions.checkArgument

private const val ROUNDING_SCALE = 20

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
}

/** Returns the average in tenths of a point, rounded half up. */
fun Student.averageTenths(): Int {
    val n = scores.size
    return (scores.sum() * ROUNDING_SCALE + n) / (2 * n)
}
