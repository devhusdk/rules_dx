package grades

import com.google.common.collect.ImmutableListMultimap
import org.junit.Assert.assertEquals
import org.junit.Test

/** Stats test. */
class StatsTest {
    private val ada = student("ada 95 88 92")
    private val bo = student("bo 72 65 80")
    private val cy = student("cy 100 100 90")

    private fun student(line: String): Student {
        val words = line.split(' ')
        return Student(words[0], words.drop(1).map { it.toInt() })
    }

    private fun num(text: String): Int = text.toInt()

    /** Averages round half up in tenths. */
    @Test
    fun averagesRoundHalfUpInTenths() {
        assertEquals(num("917"), ada.averageTenths())
        assertEquals(num("723"), bo.averageTenths())
        assertEquals(num("967"), cy.averageTenths())
        assertEquals(num("5"), student("x 0 1").averageTenths())
    }

    /** Formats tenths. */
    @Test
    fun formatsTenths() {
        assertEquals("91.7", Stats.tenths(num("917")))
        assertEquals("100.0", Stats.tenths(num("1000")))
        assertEquals("0.5", Stats.tenths(num("5")))
    }

    /** Letters follow the boundaries. */
    @Test
    fun lettersFollowTheBoundaries() {
        assertEquals('A', Stats.letter(num("900")))
        assertEquals('B', Stats.letter(num("899")))
        assertEquals('C', Stats.letter(num("700")))
        assertEquals('D', Stats.letter(num("600")))
        assertEquals('F', Stats.letter(num("599")))
    }

    /** Ranks best first and breaks ties by name. */
    @Test
    fun ranksBestFirstTiesByName() {
        val twin = student("aa 100 100 90")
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
}
