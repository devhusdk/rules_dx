package grades

import java.io.IOException
import java.io.StringReader
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

/** Grade reader test. */
class GradeReaderTest {
    private val one = """[{"name":"ada","scores":[90,80]}]"""

    private fun message(json: String): String =
        assertThrows(GradeException::class.java) { GradeReader.read(StringReader(json)) }.message!!

    /** Bundled resource is loaded from the library. */
    @Test
    fun bundledResourceIsLoadedFromTheLibrary() {
        val students = GradeReader.bundled()
        assertEquals(listOf("ada", "bo", "cy"), students.map { it.name })
        assertEquals(listOf(95, 88, 92), students[0].scores)
    }

    /** Reads one student. */
    @Test
    fun readsOneStudent() {
        val students = GradeReader.read(StringReader(one))
        assertEquals(Student("ada", listOf(90, 80)), students.single())
        assertEquals(850, students.single().averageTenths())
    }

    /** Generated build info carries the schema file. */
    @Test
    fun generatedBuildInfoCarriesTheSchemaFile() {
        assertEquals(2, BuildInfo.SCHEMA)
    }

    /** Rejects score above max. */
    @Test
    fun rejectsScoreAboveMax() {
        assertEquals(
            "score must be a whole number from 0 to 100",
            message(one.replace("90", "101")),
        )
    }

    /** Rejects negative score. */
    @Test
    fun rejectsNegativeScore() {
        assertEquals(
            "score must be a whole number from 0 to 100",
            message(one.replace("90", "-1")),
        )
    }

    /** Rejects fractional score. */
    @Test
    fun rejectsFractionalScore() {
        assertEquals(
            "score must be a whole number from 0 to 100",
            message(one.replace("90", "90.5")),
        )
    }

    /** Rejects wrong type. */
    @Test
    fun rejectsWrongType() {
        assertEquals("score must be a number", message(one.replace("90", "\"90\"")))
    }

    /** Rejects empty scores. */
    @Test
    fun rejectsEmptyScores() {
        assertEquals("scores must not be empty", message("""[{"name":"ada","scores":[]}]"""))
    }

    /** Rejects non array. */
    @Test
    fun rejectsNonArray() {
        assertEquals("grade file must hold an array", message("{}"))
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

    /** Rejects json that only alenient parser accepts. */
    @Test
    fun rejectsJsonThatOnlyALenientParserAccepts() {
        val lenient =
            listOf(
                "[{'name':'ada','scores':[1]}]",
                "[{name:\"ada\",scores:[1]}]",
                "// note\n$one",
                "$one []",
                """[{"name":"ada","scores":[1]},]""",
                "",
            )
        for (json in lenient) {
            assertEquals(json, "grade file is not valid JSON", message(json))
        }
    }

    /** Rejects broken json. */
    @Test
    fun rejectsBrokenJson() {
        assertEquals("grade file is not valid JSON", message("[{\"name\": "))
    }

    /** Rejects non object student. */
    @Test
    fun rejectsNonObjectStudent() {
        assertEquals("student must be an object", message("[1]"))
    }
}
