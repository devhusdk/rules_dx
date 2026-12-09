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
    /** The average in tenths of a point, rounded half up. */
    val averageTenths: Int
        get() = (scores.sum() * ROUNDING_SCALE + scores.size) / (2 * scores.size)

    init {
        checkArgument(name.isNotBlank(), "name is blank")
        checkArgument(scores.isNotEmpty(), "scores must not be empty")
    }
}
