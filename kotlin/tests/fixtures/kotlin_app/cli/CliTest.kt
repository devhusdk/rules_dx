package cli

import java.io.ByteArrayOutputStream
import java.io.PrintStream
import java.nio.file.Files
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** Cli test. */
class CliTest {
    /** Temp. */
    @get:Rule val temp = TemporaryFolder()

    private val out = ByteArrayOutputStream()
    private val err = ByteArrayOutputStream()

    private fun run(
        vararg args: String,
        env: Map<String, String> = emptyMap(),
    ): Int =
        Cli.run(
            args.toList(),
            env,
            PrintStream(out, true, Charsets.UTF_8),
            PrintStream(err, true, Charsets.UTF_8),
        )

    private fun stdout() = out.toString(Charsets.UTF_8).replace("\r\n", "\n").lines()

    private fun stderr() = err.toString(Charsets.UTF_8).replace("\r\n", "\n").lines()

    /** List, ranks and letters read the bundled grades. */
    @Test
    fun listsRanksAndLetters() {
        assertEquals(Cli.OK, run("list"))
        assertEquals(listOf("ada 91.7 A", "bo 72.3 C", "cy 96.7 A", ""), stdout())
        out.reset()
        assertEquals(Cli.OK, run("ranks"))
        assertEquals(listOf("1 cy 96.7 A", "2 ada 91.7 A", "3 bo 72.3 C", ""), stdout())
        out.reset()
        assertEquals(Cli.OK, run("letters"))
        assertEquals(listOf("A cy ada", "C bo", ""), stdout())
    }

    /** Show prints scores and schema comes from the generated object. */
    @Test
    fun showsScoresAndSchema() {
        assertEquals(Cli.OK, run("show", "ada"))
        assertEquals(listOf("ada 95 88 92", "average 91.7", ""), stdout())
        out.reset()
        assertEquals(Cli.OK, run("schema"))
        assertEquals(listOf("schema 2", ""), stdout())
    }

    /** File flag, env and relative paths select the input. */
    @Test
    fun fileInputIsSelected() {
        val file = temp.newFile("one.json").toPath()
        Files.writeString(file, """[{"name":"x","scores":[50]}]""")
        val expected = listOf("x 50.0 F", "")
        assertEquals(Cli.OK, run(FILE_FLAG, file.toString(), "list"))
        assertEquals(expected, stdout())
        out.reset()
        assertEquals(Cli.OK, run("list", env = mapOf("GRADES_FILE" to file.toString())))
        assertEquals(expected, stdout())
        out.reset()
        val rel = temp.newFile("rel.json").toPath()
        Files.writeString(rel, "[]")
        val env = mapOf("BUILD_WORKING_DIRECTORY" to temp.root.toString())
        assertEquals(Cli.OK, run(FILE_FLAG, "rel.json", "list", env = env))
        assertEquals(listOf(""), stdout())
    }

    /** Bad usage, unknown students and bad files exit with their codes. */
    @Test
    fun errorsExitWithTheirCodes() {
        assertEquals(Cli.NOT_FOUND, run("show", "zed"))
        assertEquals(listOf("grades: no student zed", ""), stderr())
        assertEquals(Cli.USAGE, run())
        assertEquals(Cli.USAGE, run("sell"))
        assertEquals(Cli.USAGE, run("show"))
        assertEquals(Cli.USAGE, run(FILE_FLAG))
        err.reset()
        assertEquals(Cli.BAD_FILE, run(FILE_FLAG, "/nonexistent/x.json", "list"))
        assertEquals(listOf("grades: cannot read grade file", ""), stderr())
        err.reset()
        val file = temp.newFile("bad.json").toPath()
        Files.writeString(file, """[{"name":"x","scores":[101]}]""")
        assertEquals(Cli.BAD_FILE, run(FILE_FLAG, file.toString(), "list"))
        assertEquals(
            listOf("grades: score must be a whole number from 0 to 100", ""),
            stderr(),
        )
    }

    private companion object {
        const val FILE_FLAG = "--file"
    }
}
