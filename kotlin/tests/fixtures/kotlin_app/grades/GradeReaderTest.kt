package grades

import java.io.IOException
import java.io.StringReader
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test
import org.junit.experimental.runners.Enclosed
import org.junit.runner.RunWith

private const val ONE = """[{"name":"ada","scores":[90,80]}]"""

private fun message(json: String): String =
    assertThrows(GradeException::class.java) { GradeReader.read(StringReader(json)) }.message!!

/** Grade reader test. */
@RunWith(Enclosed::class)
class GradeReaderTest {
    /** Reading good input. */
    class Loading {
        /** Bundled resource is loaded from the library. */
        @Test
        fun bundledResourceIsLoaded() {
            val students = GradeReader.bundled()
            assertEquals(listOf("ada", "bo", "cy"), students.map { it.name })
            assertEquals(listOf(FIRST_BUNDLED, SECOND_BUNDLED, THIRD_BUNDLED), students[0].scores)
        }

        /** Reads one student. */
        @Test
        fun readsOneStudent() {
            val students = GradeReader.read(StringReader(ONE))
            assertEquals(Student("ada", listOf(FIRST, SECOND)), students.single())
            assertEquals(AVERAGE, students.single().averageTenths())
        }

        /** Generated build info carries the schema file. */
        @Test
        fun buildInfoCarriesSchema() {
            assertEquals(2, BuildInfo.SCHEMA)
        }

        /** Missing resource is reported. */
        @Test
        fun missingResourceIsReported() {
            val e =
                assertThrows(IOException::class.java) {
                    GradeReader.fromResource("/grades/absent.json")
                }
            assertEquals("missing resource /grades/absent.json", e.message)
        }

        private companion object {
            const val FIRST_BUNDLED = 95
            const val SECOND_BUNDLED = 88
            const val THIRD_BUNDLED = 92
            const val FIRST = 90
            const val SECOND = 80
            const val AVERAGE = 850
        }
    }

    /** Rejecting bad scores. */
    class BadScores {
        /** Rejects score above max. */
        @Test
        fun rejectsScoreAboveMax() {
            assertEquals(
                RANGE_MESSAGE,
                message(ONE.replace("90", "101")),
            )
        }

        /** Rejects negative score. */
        @Test
        fun rejectsNegativeScore() {
            assertEquals(
                RANGE_MESSAGE,
                message(ONE.replace("90", "-1")),
            )
        }

        /** Rejects fractional score. */
        @Test
        fun rejectsFractionalScore() {
            assertEquals(
                RANGE_MESSAGE,
                message(ONE.replace("90", "90.5")),
            )
        }

        /** Rejects wrong type. */
        @Test
        fun rejectsWrongType() {
            assertEquals("score must be a number", message(ONE.replace("90", "\"90\"")))
        }

        /** Rejects empty scores. */
        @Test
        fun rejectsEmptyScores() {
            assertEquals("scores must not be empty", message("""[{"name":"ada","scores":[]}]"""))
        }

        private companion object {
            const val RANGE_MESSAGE = "score must be a whole number from 0 to 100"
        }
    }

    /** Rejecting bad documents. */
    class BadDocuments {
        /** Rejects non array. */
        @Test
        fun rejectsNonArray() {
            assertEquals("grade file must hold an array", message("{}"))
        }

        /** Rejects non string name. */
        @Test
        fun rejectsNonStringName() {
            assertEquals("name must be a string", message("""[{"name":3,"scores":[1]}]"""))
        }

        /** Rejects scores that are not an array. */
        @Test
        fun rejectsScoresThatAreNotAnArray() {
            assertEquals("scores must be an array", message("""[{"name":"ada","scores":{}}]"""))
        }

        /** Rejects non object student. */
        @Test
        fun rejectsNonObjectStudent() {
            assertEquals("student must be an object", message("[1]"))
        }

        /** Rejects broken json. */
        @Test
        fun rejectsBrokenJson() {
            assertEquals("grade file is not valid JSON", message("[{\"name\": "))
        }

        /** Rejects json that only alenient parser accepts. */
        @Test
        fun rejectsLenientJson() {
            val lenient =
                listOf(
                    "[{'name':'ada','scores':[1]}]",
                    "[{name:\"ada\",scores:[1]}]",
                    "// note\n$ONE",
                    "$ONE []",
                    """[{"name":"ada","scores":[1]},]""",
                    "",
                )
            for (json in lenient) {
                assertEquals(json, "grade file is not valid JSON", message(json))
            }
        }
    }
}
