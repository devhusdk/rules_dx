package dx.quality.scalac;

import static dx.quality.checktest.CheckTestSupport.EXIT_FAILED;
import static dx.quality.checktest.CheckTestSupport.EXIT_OK;
import static dx.quality.checktest.CheckTestSupport.NO_DIAGNOSTICS;
import static dx.quality.checktest.CheckTestSupport.SOURCE;
import static dx.quality.checktest.CheckTestSupport.compilerRequest;
import static dx.quality.checktest.CheckTestSupport.expect;
import static dx.quality.checktest.CheckTestSupport.occurrences;
import static dx.quality.checktest.CheckTestSupport.with;
import static dx.quality.checktest.CheckTestSupport.write;
import static dx.quality.checktest.CheckTestSupport.writeSrcjar;

import dx.quality.checktest.CheckTestSupport;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;

/** Tests {@link ScalacCheck} with the Scala 3 compiler jars given as arguments. */
public final class Scala3CheckTest {
  /** The jars. */
  private static final List<String> JARS = new ArrayList<>();

  /** A macro, whose implementation the compiler loads from the classpath. */
  private static final String MACRO =
      """
      package macros
      import scala.quoted.*
      object Hello:
        inline def hello: String = ${ impl }
        def impl(using Quotes): Expr[String] = Expr("hi")
      """;

  private Scala3CheckTest() {}

  /** Runs the program. */
  public static void main(final String[] args) throws IOException {
    JARS.addAll(
        compilerRequest(
            List.of(args),
            part -> part.contains("scala-library") || part.contains("scala3-library")));
    final Path dir = Files.createTempDirectory("scala3_check_test");
    CheckTestSupport.runShard(
        () -> clean(dir),
        () -> Scala3WarningCases.strictFlags(dir),
        () -> Scala3WarningCases.wartremover(dir),
        Scala3CheckTest::typeError,
        () -> Scala3WarningCases.deprecation(dir),
        () -> Scala3WarningCases.werror(dir),
        () -> Scala3WarningCases.unused(dir),
        () -> Scala3WarningCases.guards(dir),
        () -> badOption(dir),
        () ->
            ScalacInputsCases.inputsAreReleased(
                dir, JARS, "dotty.tools.dotc.Main", MACRO, "WARTS_SCALA3", List.of()),
        () -> srcjar(dir),
        () -> javaSource(dir),
        Scala3CheckTest::malformed);
    CheckTestSupport.ok();
  }

  static String check(final List<String> request) throws IOException {
    return ScalacCheck.check(with(request, JARS));
  }

  private static void clean(final Path dir) throws IOException {
    final Path source = write(dir, "clean/A.scala", "object A:\n  def f: Int = 1\n");
    final String log = check(List.of(SOURCE + source));
    expect(log.contains(EXIT_OK), "clean exits 0", log);
    expect(log.contains(NO_DIAGNOSTICS), "clean has no diagnostics", log);
  }

  private static void typeError() throws IOException {
    final Path source =
        write(
            Path.of(""),
            "scala3_err/B.scala",
            "object B {\n\tval s = \"😀\"; val n: Int = \"s\"\n}\n");
    final String log = check(List.of(SOURCE + source));
    expect(log.contains(EXIT_FAILED), "error exits 1", log);
    expect(log.contains("\"file\":\"scala3_err/B.scala\""), "file is relative to the cwd", log);
    expect(log.contains("\"line\":2,\"column\":"), "one-based line", log);
    expect(log.contains("\"column\":29"), "UTF-16 column, tab not expanded", log);
    expect(log.contains("\"tool\":\"scalac\""), "tool", log);
    expect(occurrences(log, "\"severity\":\"error\"") == 1, "exactly one error", log);
  }

  private static void badOption(final Path dir) throws IOException {
    final Path source = write(dir, "badopt/A.scala", "object A:\n  def f: Int = 1\n");
    final String log = check(List.of(SOURCE + source, "scalacopt=-source:nonsense"));
    expect(log.contains(EXIT_FAILED), "a bad option exits 1", log);
    expect(log.contains("\"severity\":\"error\""), "a bad option is an error diagnostic", log);
  }

  private static void srcjar(final Path dir) throws IOException {
    final Path jar = writeSrcjar(dir, "pkg/G.scala", "object G { val n: Int = \"s\" }\n");
    final String log = check(List.of("srcjar=" + jar));
    expect(log.contains(EXIT_FAILED), "srcjar error exits 1", log);
    expect(log.contains("gen.srcjar!/pkg/G.scala"), "srcjar entry named stably", log);
  }

  private static void javaSource(final Path dir) throws IOException {
    final Path javaSource =
        write(dir, "mixed/J.java", "public class J { public static int one() { return 1; } }\n");
    final Path scalaSource = write(dir, "mixed/S.scala", "object S { def f: Int = J.one() }\n");
    final String log = check(List.of(SOURCE + scalaSource, SOURCE + javaSource));
    expect(log.contains(EXIT_OK), "java symbols resolve without a false error", log);
  }

  private static void malformed() {
    try {
      check(List.of("nonsense"));
    } catch (IOException err) {
      return;
    }
    throw new AssertionError("a malformed request line must fail");
  }
}
