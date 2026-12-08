package grades

import com.google.common.collect.ImmutableListMultimap
import org.junit.Assert.assertEquals
import org.junit.Test

/** Stats test. */
class StatsTest {
    private val ada = Student("ada", listOf(ADA_FIRST, ADA_SECOND, ADA_THIRD))
    private val bo = Student("bo", listOf(BO_FIRST, BO_SECOND, BO_THIRD))
    private val cy = Student("cy", listOf(CY_FIRST, CY_FIRST, CY_THIRD))

    /** Averages round half up in tenths. */
    @Test
    fun averagesRoundHalfUpInTenths() {
        assertEquals(ADA_AVERAGE, ada.averageTenths())
        assertEquals(BO_AVERAGE, bo.averageTenths())
        assertEquals(CY_AVERAGE, cy.averageTenths())
        assertEquals(HALF_TENTH, Student("x", listOf(0, 1)).averageTenths())
    }

    /** Formats tenths. */
    @Test
    fun formatsTenths() {
        assertEquals("91.7", Stats.tenths(ADA_AVERAGE))
        assertEquals("100.0", Stats.tenths(FULL_TENTHS))
        assertEquals("0.5", Stats.tenths(HALF_TENTH))
    }

    /** Letters follow the boundaries. */
    @Test
    fun lettersFollowTheBoundaries() {
        assertEquals('A', Stats.letter(A_MIN))
        assertEquals('B', Stats.letter(A_MIN - 1))
        assertEquals('C', Stats.letter(C_MIN))
        assertEquals('D', Stats.letter(D_MIN))
        assertEquals('F', Stats.letter(D_MIN - 1))
    }

    /** Ranks best first and breaks ties by name. */
    @Test
    fun ranksBestFirstTiesByName() {
        val twin = Student("aa", listOf(CY_FIRST, CY_FIRST, CY_THIRD))
        assertEquals(
            listOf("aa", "cy", "ada", "bo"),
            Stats.ranked(listOf(bo, ada, cy, twin)).map { it.name },
        )
    }

    /** Groups by letter. */
    @Test
    fun groupsByLetter() {
        val grouped: ImmutableListMultimap<Char, Student> = Stats.byLetter(listOf(ada, bo, cy))
        assertEquals(listOf("cy", "ada"), grouped['A'].map { it.name })
        assertEquals(listOf("bo"), grouped['C'].map { it.name })
        assertEquals(setOf('A', 'C'), grouped.keySet())
    }

    private companion object {
        const val ADA_FIRST = 95
        const val ADA_SECOND = 88
        const val ADA_THIRD = 92
        const val BO_FIRST = 72
        const val BO_SECOND = 65
        const val BO_THIRD = 80
        const val CY_FIRST = 100
        const val CY_THIRD = 90
        const val ADA_AVERAGE = 917
        const val BO_AVERAGE = 723
        const val CY_AVERAGE = 967
        const val HALF_TENTH = 5
        const val FULL_TENTHS = 1000
        const val A_MIN = 900
        const val C_MIN = 700
        const val D_MIN = 600
    }
}
