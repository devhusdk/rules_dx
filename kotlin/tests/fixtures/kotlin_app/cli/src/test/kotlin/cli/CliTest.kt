package cli

import java.io.ByteArrayOutputStream
import java.io.PrintStream
import java.nio.file.Files
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.experimental.runners.Enclosed
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith

private const val FILE_FLAG = "--file"

/** Cli test. */
@RunWith(Enclosed::class)
class CliTest {
    /** Commands that print grades. */
    class Printing {
        private val cli = CliRunner()

        /** List reads the bundled grades. */
        @Test
        fun listReadsTheBundledGrades() {
            assertEquals(Cli.OK, cli.run("list"))
            assertEquals(lines("ada 91.7 A", "bo 72.3 C", "cy 96.7 A"), cli.stdout())
        }

        /** Ranks and letters. */
        @Test
        fun ranksAndLetters() {
            assertEquals(Cli.OK, cli.run("ranks"))
            assertEquals(lines("1 cy 96.7 A", "2 ada 91.7 A", "3 bo 72.3 C"), cli.stdout())
            cli.out.reset()
            assertEquals(Cli.OK, cli.run("letters"))
            assertEquals(lines("A cy ada", "C bo"), cli.stdout())
        }

        /** Show prints scores. */
        @Test
        fun showPrintsScores() {
            assertEquals(Cli.OK, cli.run("show", "ada"))
            assertEquals(lines("ada 95 88 92", "average 91.7"), cli.stdout())
        }

        /** Schema comes from the generated object. */
        @Test
        fun schemaFromGeneratedObject() {
            assertEquals(Cli.OK, cli.run("schema"))
            assertEquals(lines("schema 2"), cli.stdout())
        }
    }

    /** Commands that fail. */
    class Failing {
        /** Temp. */
        @get:Rule val temp = TemporaryFolder()

        private val cli = CliRunner()

        /** Unknown student exits4. */
        @Test
        fun unknownStudentExits4() {
            assertEquals(Cli.NOT_FOUND, cli.run("show", "zed"))
            assertEquals(lines("grades: no student zed"), cli.stderr())
        }

        /** Bad usage exits2. */
        @Test
        fun badUsageExits2() {
            assertEquals(Cli.USAGE, cli.run())
            assertEquals(Cli.USAGE, cli.run("sell"))
            assertEquals(Cli.USAGE, cli.run("show"))
            assertEquals(Cli.USAGE, cli.run(FILE_FLAG))
        }

        /** Missing file exits3. */
        @Test
        fun missingFileExits3() {
            assertEquals(Cli.BAD_FILE, cli.run(FILE_FLAG, "/nonexistent/x.json", "list"))
            assertEquals(lines("grades: cannot read grade file"), cli.stderr())
        }

        /** Malformed file exits3. */
        @Test
        fun malformedFileExits3() {
            val file = temp.newFile("bad.json").toPath()
            Files.writeString(file, """[{"name":"x","scores":[101]}]""")
            assertEquals(Cli.BAD_FILE, cli.run(FILE_FLAG, file.toString(), "list"))
            assertEquals(
                lines("grades: score must be a whole number from 0 to 100"),
                cli.stderr(),
            )
        }
    }

    /** Commands that read a chosen file. */
    class Reading {
        /** Temp. */
        @get:Rule val temp = TemporaryFolder()

        private val cli = CliRunner()

        /** File flag and env select the input. */
        @Test
        fun fileFlagAndEnvSelectTheInput() {
            val file = temp.newFile("one.json").toPath()
            Files.writeString(file, """[{"name":"x","scores":[50]}]""")
            assertEquals(Cli.OK, cli.run(FILE_FLAG, file.toString(), "list"))
            assertEquals(lines("x 50.0 F"), cli.stdout())
            cli.out.reset()
            assertEquals(
                Cli.OK,
                cli.run("list", env = mapOf("GRADES_FILE" to file.toString())),
            )
            assertEquals(lines("x 50.0 F"), cli.stdout())
        }

        /** Relative file resolves against the invoking directory. */
        @Test
        fun relativeFileUsesInvokingDir() {
            val file = temp.newFile("rel.json").toPath()
            Files.writeString(file, "[]")
            val env = mapOf("BUILD_WORKING_DIRECTORY" to temp.root.toString())
            assertEquals(Cli.OK, cli.run(FILE_FLAG, "rel.json", "list", env = env))
            assertEquals("", cli.stdout())
        }
    }
}

private fun lines(vararg text: String): String = text.joinToString("\n", postfix = "\n")

private class CliRunner {
    val out = ByteArrayOutputStream()
    private val err = ByteArrayOutputStream()

    fun run(
        vararg args: String,
        env: Map<String, String> = emptyMap(),
    ): Int =
        Cli.run(
            args = args.toList(),
            env = env,
            out = PrintStream(out, true, Charsets.UTF_8),
            err = PrintStream(err, true, Charsets.UTF_8),
        )

    fun stdout() = out.toString(Charsets.UTF_8).replace("\r\n", "\n")

    fun stderr() = err.toString(Charsets.UTF_8).replace("\r\n", "\n")
}
