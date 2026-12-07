package dx.quality.scalac;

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
import java.util.Locale;

/**
 * Self-checking test for the Scala 3 frontend of {@link ScalacCheck}; exits non-zero on the first
 * failed expectation.
 *
 * <p>Each argument is the runfiles path of one Scala 3 compiler jar.
 */
public final class Scala3CheckTest {
  /** The jars. */
  private static final List<String> JARS = new ArrayList<>();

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
        () -> strictFlags(dir),
        () -> wartremover(dir),
        Scala3CheckTest::typeError,
        () -> deprecation(dir),
        () -> werror(dir),
        () -> unused(dir),
        () -> guards(dir),
        () -> badOption(dir),
        () -> srcjar(dir),
        () -> javaSource(dir),
        Scala3CheckTest::malformed);
    System.out.println("ok");
  }

  private static String check(final List<String> request) throws IOException {
    return ScalacCheck.check(with(request, JARS));
  }

  private static void wartremover(final Path dir) throws IOException {
    CheckTestSupport.wartremoverCheck(
        request -> {
          try {
            return check(request);
          } catch (IOException err) {
            throw new IllegalStateException(err);
          }
        },
        dir,
        "WARTS_SCALA3",
        "object Clean { def f: Int = 1 }\n",
        "object Bug { val x: String = null }\n",
        "object Style { var n: Int = 0 }\n");
  }

  private static void strictFlags(final Path dir) throws IOException {
    CheckTestSupport.strictFlagsCheck(
        request -> {
          try {
            return check(request);
          } catch (IOException err) {
            throw new IllegalStateException(err);
          }
        },
        "scalacopt",
        dir,
        "scala",
        "object Clean { def f: Int = 1 }\n",
        "import scala.collection.mutable\nobject Dirty { def f: Int = 1 }\n",
        "nused");
    final Path deprecated = write(dir, "strict_deprecated/D.scala", DEPRECATED);
    final String log =
        check(
            CheckTestSupport.with(
                List.of("source=" + deprecated), CheckTestSupport.strictFlags("scalacopt")));
    expect(log.contains("\"exit\":1"), "strict flags fail deprecated use", log);
    expect(log.contains("is deprecated"), "deprecated use is reported in full", log);
    CheckTestSupport.strictFlagsCheck(
        request -> {
          try {
            return check(request);
          } catch (IOException err) {
            throw new IllegalStateException(err);
          }
        },
        "scalacopt",
        dir.resolve("feature"),
        "scala",
        "object Clean { def f: Int = 1 }\n",
        "object F:\n  implicit def asText(n: Int): String = n.toString\n",
        "implicitConversions");
  }

  private static void clean(final Path dir) throws IOException {
    final Path source = write(dir, "clean/A.scala", "object A:\n  def f: Int = 1\n");
    final String log = check(List.of("source=" + source));
    expect(log.contains("\"exit\":0"), "clean exits 0", log);
    expect(log.contains("\"diagnostics\":[]"), "clean has no diagnostics", log);
  }

  private static void typeError() throws IOException {
    // A tab and a non-BMP character (two UTF-16 units) precede the error on line 2.
    final Path source =
        write(
            Path.of(""),
            "scala3_err/B.scala",
            "object B {\n\tval s = \"😀\"; val n: Int = \"s\"\n}\n");
    final String log = check(List.of("source=" + source));
    expect(log.contains("\"exit\":1"), "error exits 1", log);
    expect(log.contains("\"file\":\"scala3_err/B.scala\""), "file is relative to the cwd", log);
    expect(log.contains("\"line\":2,\"column\":"), "one-based line", log);
    expect(log.contains("\"column\":29"), "UTF-16 column, tab not expanded", log);
    expect(log.contains("\"tool\":\"scalac\""), "tool", log);
    expect(occurrences(log, "\"severity\":\"error\"") == 1, "exactly one error", log);
  }

  /** The deprecated. */
  private static final String DEPRECATED =
      "object D:\n  @deprecated(\"no\", \"1\") def old: Int = 1\n  def g: Int = old\n";

  private static void deprecation(final Path dir) throws IOException {
    final Path source = write(dir, "deprecation/D.scala", DEPRECATED);
    final String log = check(List.of("source=" + source, "scalacopt=-deprecation"));
    expect(log.contains("\"exit\":0"), "warnings do not fail", log);
    expect(log.contains("\"severity\":\"warning\""), "deprecation warning", log);
    expect(log.contains("\"line\":3"), "warning line", log);
  }

  private static void werror(final Path dir) throws IOException {
    final Path source = write(dir, "werror/D.scala", DEPRECATED);
    final String log =
        check(List.of("source=" + source, "scalacopt=-deprecation", "scalacopt=-Werror"));
    expect(log.contains("\"exit\":1"), "werror exits 1", log);
    // dotc reports each warning as an error at its own position, with no sentinel entry.
    expect(log.contains("\"line\":3"), "the warning becomes an error at its line", log);
    expect(log.contains("\"severity\":\"error\""), "werror makes the warning an error", log);
  }

  private static void unused(final Path dir) throws IOException {
    final Path source =
        write(
            dir,
            "unused/U.scala",
            """
            import scala.collection.mutable
            object U:
              private val n: Int = 1
              def f: Int = 2
            """);
    final String log = check(List.of("source=" + source, "scalacopt=-Wunused:all"));
    expect(log.contains("\"exit\":0"), "unused code does not fail", log);
    expect(
        occurrences(log, "\"severity\":\"warning\"") == 2, "one import and one private val", log);
    expect(
        occurrences(log.toLowerCase(Locale.ROOT), "unused") >= 2,
        "both warnings mention unused",
        log);
  }

  private static void guard(final Path dir, final String name, final String body)
      throws IOException {
    final Path source = write(dir, "guards/" + name + ".scala", body);
    final String log =
        check(
            List.of(
                "source=" + source,
                "scalacopt=-Wvalue-discard",
                "scalacopt=-Wnonunit-statement",
                "scalacopt=-Werror"));
    expect(log.contains("\"exit\":1"), name + " fails under -Werror", log);
    expect(log.contains("scala.concurrent.Future[Int]"), name + " reported", log);
  }

  private static void guards(final Path dir) throws IOException {
    guard(
        dir,
        "Discard",
        """
        import scala.concurrent.Future
        object Discard:
          def f: Future[Int] = Future.successful(1)
          def g: Unit = f
        """);
    guard(
        dir,
        "Statement",
        """
        import scala.concurrent.Future
        object Statement:
          def f: Future[Int] = Future.successful(1)
          def g: Int =
            f
            2
        """);
  }

  private static void badOption(final Path dir) throws IOException {
    final Path source = write(dir, "badopt/A.scala", "object A:\n  def f: Int = 1\n");
    final String log = check(List.of("source=" + source, "scalacopt=-source:nonsense"));
    expect(log.contains("\"exit\":1"), "a bad option exits 1", log);
    expect(log.contains("\"severity\":\"error\""), "a bad option is an error diagnostic", log);
  }

  private static void srcjar(final Path dir) throws IOException {
    final Path jar = writeSrcjar(dir, "pkg/G.scala", "object G { val n: Int = \"s\" }\n");
    final String log = check(List.of("srcjar=" + jar));
    expect(log.contains("\"exit\":1"), "srcjar error exits 1", log);
    expect(log.contains("gen.srcjar!/pkg/G.scala"), "srcjar entry named stably", log);
  }

  private static void javaSource(final Path dir) throws IOException {
    final Path javaSource =
        write(dir, "mixed/J.java", "public class J { public static int one() { return 1; } }\n");
    final Path scalaSource = write(dir, "mixed/S.scala", "object S { def f: Int = J.one() }\n");
    final String log = check(List.of("source=" + scalaSource, "source=" + javaSource));
    expect(log.contains("\"exit\":0"), "java symbols resolve without a false error", log);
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
