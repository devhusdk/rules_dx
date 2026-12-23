package dx.quality.kotlinc;

import static dx.quality.checktest.CheckTestSupport.EXIT_FAILED;
import static dx.quality.checktest.CheckTestSupport.EXIT_OK;
import static dx.quality.checktest.CheckTestSupport.NO_DIAGNOSTICS;
import static dx.quality.checktest.CheckTestSupport.SOURCE;
import static dx.quality.checktest.CheckTestSupport.compilerRequest;
import static dx.quality.checktest.CheckTestSupport.expect;
import static dx.quality.checktest.CheckTestSupport.with;
import static dx.quality.checktest.CheckTestSupport.write;

import dx.quality.checktest.CheckTestSupport;
import dx.quality.checktest.CompilerChecks;
import dx.quality.checktest.HeldInputs;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;

/** Tests {@link KotlincCheck} with the compiler jars given as arguments. */
public final class KotlincCheckTest {
  /** The compiler. */
  private static final List<String> COMPILER = new ArrayList<>();

  private KotlincCheckTest() {}

  /** Runs the program. */
  public static void main(final String[] args) throws IOException {
    COMPILER.addAll(compilerRequest(List.of(args), part -> part.endsWith("kotlin-stdlib.jar")));
    final Path dir = Files.createTempDirectory("kotlinc_check_test");
    CheckTestSupport.runShard(
        () -> clean(dir),
        () -> strictFlags(dir),
        KotlincCheckTest::typeError,
        () -> werror(dir),
        () -> javaSource(dir),
        () -> friend(dir),
        () -> inputsAreReleased(dir));
    CheckTestSupport.ok();
  }

  private static String check(final List<String> request) throws IOException {
    return KotlincCheck.check(with(request, COMPILER));
  }

  private static void inputsAreReleased(final Path dir) throws IOException {
    final Path held = dir.resolve("held");
    final Path source =
        write(
            held,
            "Held.kt",
            """
            annotation class Open
            @Open class Held
            class Kept : Held()
            val used = org.jetbrains.kotlin.allopen.AllOpenPluginNames.PLUGIN_ID
            """);
    HeldInputs.releasedBy(
        KotlincCheck::check,
        held,
        with(
            List.of(
                SOURCE + source,
                "classpath=" + CompilerChecks.runfile("ALLOPEN_JAR"),
                "plugin=" + CompilerChecks.runfile("ALLOPEN_JAR"),
                "pluginopt=plugin:org.jetbrains.kotlin.allopen:annotation=Open"),
            COMPILER));
  }

  private static void strictFlags(final Path dir) throws IOException {
    CompilerChecks.strictFlagsCheck(
        KotlincCheckTest::check,
        "kotlincopt",
        dir,
        "kt",
        "fun f(): Int = 1\n",
        "fun f(): Int {\n    val unused = 1\n    return 2\n}\n",
        "UNUSED_VARIABLE");
  }

  private static void clean(final Path dir) throws IOException {
    final Path source = write(dir, "clean/A.kt", "fun f(): Int = 1\n");
    final String log = check(List.of(SOURCE + source));
    expect(log.contains(EXIT_OK), "clean exits 0", log);
    expect(log.contains(NO_DIAGNOSTICS), "clean has no diagnostics", log);
  }

  private static void typeError() throws IOException {
    final Path source =
        write(Path.of(""), "kotlinc_err/B.kt", "fun f(): Int {\n\treturn \"s\"\n}\n");
    final String log = check(List.of(SOURCE + source));
    expect(log.contains(EXIT_FAILED), "error exits 1", log);
    expect(log.contains("\"file\":\"kotlinc_err/B.kt\""), "file is relative to the cwd", log);
    expect(log.contains("\"line\":2,\"column\":9"), "UTF-16 column, tab not expanded", log);
    expect(log.contains("\"severity\":\"error\""), "severity error", log);
    expect(log.contains("\"code\":\"RETURN_TYPE_MISMATCH\""), "internal diagnostic name", log);
    expect(
        log.indexOf("\"severity\":\"error\"") == log.lastIndexOf("\"severity\":\"error\""),
        "exactly one error",
        log);
  }

  private static void werror(final Path dir) throws IOException {
    final Path source = write(dir, "werror/C.kt", "fun f(): Int { val a = 1 as Int; return a }\n");
    final String log = check(List.of(SOURCE + source, "kotlincopt=-Werror"));
    expect(log.contains(EXIT_FAILED), "werror exits 1", log);
    expect(log.contains("\"severity\":\"warning\""), "warning kept", log);
    expect(log.contains("\"code\":\"" + KotlincCheck.WERROR_CODE + "\""), "werror sentinel", log);
  }

  private static void javaSource(final Path dir) throws IOException {
    final Path javaSource =
        write(dir, "mixed/J.java", "public class J { public static int one() { return 1; } }\n");
    final Path kotlinSource = write(dir, "mixed/K.kt", "fun f(): Int = J.one()\n");
    final String log = check(List.of(SOURCE + kotlinSource, SOURCE + javaSource));
    expect(log.contains(EXIT_OK), "java symbols resolve without a false error", log);
  }

  private static void friend(final Path dir) throws IOException {
    final Path source = write(dir, "friend/A.kt", "fun f(): Int = 1\n");
    final String log =
        check(List.of(SOURCE + source, "module=lib", "friend=" + dir.resolve("none.jar")));
    expect(log.contains(EXIT_OK), "module and friend flags are accepted", log);
  }
}
