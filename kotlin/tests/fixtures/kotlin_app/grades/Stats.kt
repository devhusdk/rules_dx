package grades

import com.google.common.collect.ImmutableListMultimap
import com.google.common.collect.Multimaps

/** Ranks and groups students. */
object Stats {
    private const val TENTHS = 10
    private const val GRADE_A = 900
    private const val GRADE_B = 800
    private const val GRADE_C = 700
    private const val GRADE_D = 600

    /** Formats tenths as a decimal. */
    fun tenths(value: Int): String = "${value / TENTHS}.${value % TENTHS}"

    /** Returns the letter grade for an average in tenths. */
    fun letter(averageTenths: Int): Char =
        when {
            averageTenths >= GRADE_A -> 'A'
            averageTenths >= GRADE_B -> 'B'
            averageTenths >= GRADE_C -> 'C'
            averageTenths >= GRADE_D -> 'D'
            else -> 'F'
        }

    /** Returns students from best to worst average, ties by name. */
    fun ranked(students: List<Student>): List<Student> =
        students.sortedWith(compareByDescending<Student> { it.averageTenths() }.thenBy { it.name })

    /** Groups students by letter grade, best first. */
    fun byLetter(students: List<Student>): ImmutableListMultimap<Char, Student> =
        Multimaps.index(ranked(students)) { letter(it.averageTenths()) }
}
