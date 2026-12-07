package dx.quality.scalac;

import static dx.quality.checktest.CheckTestSupport.compilerRequest;
import static dx.quality.checktest.CheckTestSupport.expect;
import static dx.quality.checktest.CheckTestSupport.occurrences;
import static dx.quality.checktest.CheckTestSupport.with;
import static dx.quality.checktest.CheckTestSupport.write;
import static dx.quality.checktest.CheckTestSupport.writeSrcjar;

import dx.quality.checktest.CheckTestSupport;
import dx.quality.worker.Diagnostics.Entry;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;

/**
 * Self-checking test for {@link ScalacCheck}; exits non-zero on the first failed expectation.
 *
 * <p>Each argument is the runfiles path of one compiler or library jar.
 */
public final class ScalacCheckTest {
  /** The jars. */
  private static final List<String> JARS = new ArrayList<>();

  private ScalacCheckTest() {}

  /** Runs the program. */
  public static void main(final String[] args) throws IOException {
    JARS.addAll(
        compilerRequest(
            List.of(args),
            part -> part.contains("scala-library") || part.contains("scala_library")));
    final Path dir = Files.createTempDirectory("scalac_check_test");
    CheckTestSupport.runShard(
        () -> clean(dir),
        () -> strictFlags(dir),
        () -> wartremover(dir),
        ScalacCheckTest::typeError,
        () -> deprecation(dir),
        () -> werror(dir),
        () -> unused(dir),
        () -> unusedOverridesInfo(dir),
        () -> guards(dir),
        () -> srcjar(dir),
        () -> javaSource(dir),
        ScalacCheckTest::malformed,
        ScalacCheckTest::settleDropsDepOnlyWerror,
        ScalacCheckTest::settleKeepsMixedWerror,
        ScalacCheckTest::missingDepWarningHasItsOwnCode,
        () -> analyzerKeyIsAccepted(dir),
        ScalacCheckTest::directOptionsPairJarsWithTargets,
        () -> directWithoutAnalyzerFails(dir));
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
        "WARTS_SCALA2",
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
        "object Dirty { def f(o: AnyRef): String = s\"$o\" }\n",
        "toString");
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
        "object F { implicit def asText(n: Int): String = n.toString }\n",
        "implicitConversions");
  }

  private static void clean(final Path dir) throws IOException {
    final Path source = write(dir, "clean/A.scala", "object A { def f: Int = 1 }\n");
    final String log = check(List.of("source=" + source));
    expect(log.contains("\"exit\":0"), "clean exits 0", log);
    expect(log.contains("\"diagnostics\":[]"), "clean has no diagnostics", log);
  }

  private static void typeError() throws IOException {
    // A tab and a non-BMP character (two UTF-16 units) precede the error on line 2.
    final Path source =
        write(
            Path.of(""),
            "scalac_err/B.scala",
            "object B {\n\tval s = \"😀\"; val n: Int = \"s\"\n}\n");
    final String log = check(List.of("source=" + source));
    expect(log.contains("\"exit\":1"), "error exits 1", log);
    expect(log.contains("\"file\":\"scalac_err/B.scala\""), "file is relative to the cwd", log);
    expect(log.contains("\"line\":2,\"column\":29"), "UTF-16 column, tab not expanded", log);
    expect(log.contains("\"severity\":\"error\""), "severity error", log);
    expect(log.contains("\"code\":\"scalac\""), "coarse code", log);
    expect(log.contains("\"tool\":\"scalac\""), "tool", log);
    expect(
        log.indexOf("\"severity\":\"error\"") == log.lastIndexOf("\"severity\":\"error\""),
        "exactly one error",
        log);
  }

  /** The deprecated. */
  private static final String DEPRECATED =
      "object D {\n  @deprecated(\"no\", \"1\") def old: Int = 1\n  def g: Int = old\n}\n";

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
    expect(log.contains("\"severity\":\"warning\""), "warning kept", log);
    expect(log.contains("\"code\":\"" + ScalacCheck.WERROR_CODE + "\""), "werror sentinel", log);
  }

  /** The unused. */
  private static final String UNUSED_SOURCE =
      """
      import scala.collection.mutable
      object U {
        private val n: Int = 1
        def f: Int = 2
      }
      """;

  private static void unused(final Path dir) throws IOException {
    final Path source = write(dir, "unused/U.scala", UNUSED_SOURCE);
    final String log = check(List.of("source=" + source, "scalacopt=-Wunused:_"));
    expect(log.contains("\"exit\":0"), "unused code does not fail", log);
    final String warning = "\"severity\":\"warning\"";
    expect(occurrences(log, warning) == 2, "one import and one private val", log);
    expect(log.contains("Unused import"), "unused import reported", log);
    expect(log.contains("is never used"), "unused private val reported", log);
  }

  private static void unusedOverridesInfo(final Path dir) throws IOException {
    final Path source = write(dir, "unused_info/U.scala", UNUSED_SOURCE);
    final String log =
        check(
            List.of(
                "source=" + source,
                "scalacopt=-Wunused:_",
                "scalacopt=-Wconf:cat=unused:info",
                "scalacopt=-Wconf:cat=unused:w"));
    expect(occurrences(log, "\"severity\":\"warning\"") == 2, "last -Wconf keeps warnings", log);
  }

  /** The guards. */
  private static final List<String> GUARD_SOURCES =
      List.of(
          "scalacopt=-Wvalue-discard",
          "scalacopt=-Wnonunit-statement",
          "scalacopt=-Xlint:missing-interpolator,nonlocal-return",
          "scalacopt=-Werror");

  private static void guard(
      final Path dir, final String name, final String body, final String message)
      throws IOException {
    final Path source = write(dir, "guards/" + name + ".scala", body);
    final List<String> request = new ArrayList<>(GUARD_SOURCES);
    request.add("source=" + source);
    final String log = check(request);
    expect(log.contains("\"exit\":1"), name + " fails under -Werror", log);
    expect(log.contains(message), name + " reported", log);
  }

  private static void guards(final Path dir) throws IOException {
    guard(
        dir,
        "Discard",
        """
        import scala.concurrent.Future
        object Discard {
          def f: Future[Int] = Future.successful(1)
          def g: Unit = f
        }
        """,
        "value of type scala.concurrent.Future[Int]");
    guard(
        dir,
        "Statement",
        """
        import scala.concurrent.Future
        object Statement {
          def f: Future[Int] = Future.successful(1)
          def g: Int = { f; 2 }
        }
        """,
        "value of type scala.concurrent.Future[Int]");
    guard(
        dir,
        "Interpolator",
        "object Interpolator {\n  val n: Int = 1\n  def g: String = \"n is $n\"\n}\n",
        "possible missing interpolator");
    guard(
        dir,
        "NonLocal",
        """
        object NonLocal {
          def g(xs: List[Int]): Int = {
            xs.foreach { x => if (x > 0) return x }
            0
          }
        }
        """,
        "return statement uses an exception");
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

  private static Entry entry(final String severity, final String code) {
    return new Entry("", 0, 0, severity, code, "m");
  }

  private static void settleDropsDepOnlyWerror() {
    final List<Entry> entries = new ArrayList<>();
    entries.add(entry("warning", ScalacCheck.UNUSED_DEP_CODE));
    entries.add(entry("error", ScalacCheck.WERROR_CODE));
    expect(ScalacCheck.settle(entries) == 0, "dep-only warnings exit 0", "");
    expect(entries.size() == 1, "werror entry is dropped", "");
  }

  private static void missingDepWarningHasItsOwnCode() {
    final String message =
        "Target '//p:dep' is used but isn't explicitly declared, please add it to the deps.";
    expect(
        ScalacCheck.codeOf("warning", "", message).equals(ScalacCheck.MISSING_DEP_CODE),
        "missing dep code",
        "");
    expect(
        ScalacCheck.codeOf("warning", "A.scala", message).equals(ScalacCheck.MISSING_DEP_CODE),
        "positioned missing dep code",
        "");
    final List<Entry> entries = new ArrayList<>();
    entries.add(entry("warning", ScalacCheck.MISSING_DEP_CODE));
    entries.add(entry("error", ScalacCheck.WERROR_CODE));
    expect(ScalacCheck.settle(entries) == 0, "missing dep only warnings exit 0", "");
  }

  private static void settleKeepsMixedWerror() {
    final List<Entry> entries = new ArrayList<>();
    entries.add(entry("warning", ScalacCheck.UNUSED_DEP_CODE));
    entries.add(entry("warning", ScalacCheck.GENERIC_CODE));
    entries.add(entry("error", ScalacCheck.WERROR_CODE));
    expect(ScalacCheck.settle(entries) == 1, "mixed warnings still fail", "");
    expect(entries.size() == 3, "werror entry is kept", "");
  }

  private static void analyzerKeyIsAccepted(final Path dir) throws IOException {
    final Path source = write(dir, "analyzer/A.scala", "object A { def f: Int = 1 }\n");
    try {
      check(List.of("source=" + source, "analyzer=" + dir.resolve("missing.jar")));
    } catch (IOException err) {
      expect(
          !String.valueOf(err.getMessage()).contains("unknown request key"),
          "analyzer= is a known key",
          err.getMessage());
    }
  }

  private static void directOptionsPairJarsWithTargets() throws IOException {
    final List<String> options =
        ScalacCheck.directOptions(
            List.of("a/x.jar\t//a:x", "a/y.jar\t//a:x", "b/z\\;1.jar\t//b:z\\;1"));
    final String log = String.join("\n", options);
    expect(
        options.equals(
            List.of(
                "-P:dependency-analyzer:direct-jars:a/x.jar;a/y.jar;b/z\\;1.jar",
                "-P:dependency-analyzer:direct-targets://a:x;//a:x;//b:z\\;1")),
        "direct= values become aligned direct-jars and direct-targets options",
        log);
    try {
      ScalacCheck.directOptions(List.of("a/x.jar"));
      expect(/* condition= */ false, "a direct= value without a tab fails", "");
    } catch (IOException err) {
      expect(err.getMessage().contains("malformed direct="), "malformed direct= message", "");
    }
  }

  private static void directWithoutAnalyzerFails(final Path dir) throws IOException {
    final Path source = write(dir, "direct/A.scala", "object A { def f: Int = 1 }\n");
    try {
      check(List.of("source=" + source, "direct=a/x.jar\t//a:x"));
      expect(/* condition= */ false, "direct= without analyzer= fails", "");
    } catch (IOException err) {
      expect(err.getMessage().contains("no analyzer="), "direct= without analyzer= message", "");
    }
  }
}
