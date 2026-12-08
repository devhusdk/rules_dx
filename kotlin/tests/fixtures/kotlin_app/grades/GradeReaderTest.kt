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
    fun bundledResourceIsLoaded() {
        val students = GradeReader.bundled()
        assertEquals(listOf("ada", "bo", "cy"), students.map { it.name })
        assertEquals("95 88 92", students[0].scores.joinToString(" "))
    }

    /** Reads one student. */
    @Test
    fun readsOneStudent() {
        val student = GradeReader.read(StringReader(one)).single()
        assertEquals("ada", student.name)
        assertEquals("90 80", student.scores.joinToString(" "))
        assertEquals("850", student.averageTenths().toString())
        assertEquals("2", BuildInfo.SCHEMA.toString())
    }

    /** Rejects scores outside 0 to 100 or not whole. */
    @Test
    fun rejectsBadScores() {
        for (bad in listOf("101", "-1", "90.5")) {
            assertEquals(
                bad,
                "score must be a whole number from 0 to 100",
                message(one.replace("90", bad)),
            )
        }
        assertEquals("score must be a number", message(one.replace("90", "\"90\"")))
        assertEquals("scores must not be empty", message("""[{"name":"ada","scores":[]}]"""))
        assertEquals("scores must be an array", message("""[{"name":"ada","scores":{}}]"""))
    }

    /** Rejects documents with the wrong shape. */
    @Test
    fun rejectsWrongShapes() {
        assertEquals("grade file must hold an array", message("{}"))
        assertEquals("name must be a string", message("""[{"name":3,"scores":[1]}]"""))
        assertEquals("student must be an object", message("[1]"))
        assertEquals("grade file is not valid JSON", message("[{\"name\": "))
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

    /** Rejects json that only a lenient parser accepts. */
    @Test
    fun rejectsLenientJson() {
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
}
