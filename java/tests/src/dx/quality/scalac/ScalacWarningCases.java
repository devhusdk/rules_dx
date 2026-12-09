package dx.quality.scalac;

import static dx.quality.checktest.CheckTestSupport.EXIT_FAILED;
import static dx.quality.checktest.CheckTestSupport.EXIT_OK;
import static dx.quality.checktest.CheckTestSupport.SOURCE;
import static dx.quality.checktest.CheckTestSupport.expect;
import static dx.quality.checktest.CheckTestSupport.occurrences;
import static dx.quality.checktest.CheckTestSupport.write;

import dx.quality.checktest.CheckTestSupport;
import dx.quality.checktest.CompilerChecks;
import java.io.IOException;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;

/** Warning cases of {@link ScalacCheckTest}. */
final class ScalacWarningCases {
  /** The log marker of a warning. */
  private static final String WARNING = "\"severity\":\"warning\"";

  private ScalacWarningCases() {}

  static void wartremover(final Path dir) throws IOException {
    CompilerChecks.wartremoverCheck(
        ScalacCheckTest::check,
        dir,
        "WARTS_SCALA2",
        "object Clean { def f: Int = 1 }\n",
        "object Bug { val x: String = null }\n",
        "object Style { var n: Int = 0 }\n");
  }

  static void strictFlags(final Path dir) throws IOException {
    CompilerChecks.strictFlagsCheck(
        ScalacCheckTest::check,
        "scalacopt",
        dir,
        "scala",
        "object Clean { def f: Int = 1 }\n",
        "object Dirty { def f(o: AnyRef): String = s\"$o\" }\n",
        "toString");
    final Path deprecated = write(dir, "strict_deprecated/D.scala", DEPRECATED);
    final String log =
        ScalacCheckTest.check(
            CheckTestSupport.with(
                List.of(SOURCE + deprecated), CompilerChecks.strictFlags("scalacopt")));
    expect(log.contains(EXIT_FAILED), "strict flags fail deprecated use", log);
    expect(log.contains("is deprecated"), "deprecated use is reported in full", log);
    CompilerChecks.strictFlagsCheck(
        ScalacCheckTest::check,
        "scalacopt",
        dir.resolve("feature"),
        "scala",
        "object Clean { def f: Int = 1 }\n",
        "object F { implicit def asText(n: Int): String = n.toString }\n",
        "implicitConversions");
  }

  /** The deprecated. */
  private static final String DEPRECATED =
      "object D {\n  @deprecated(\"no\", \"1\") def old: Int = 1\n  def g: Int = old\n}\n";

  static void deprecation(final Path dir) throws IOException {
    final Path source = write(dir, "deprecation/D.scala", DEPRECATED);
    final String log = ScalacCheckTest.check(List.of(SOURCE + source, "scalacopt=-deprecation"));
    expect(log.contains(EXIT_OK), "warnings do not fail", log);
    expect(log.contains(WARNING), "deprecation warning", log);
    expect(log.contains("\"line\":3"), "warning line", log);
  }

  static void werror(final Path dir) throws IOException {
    final Path source = write(dir, "werror/D.scala", DEPRECATED);
    final String log =
        ScalacCheckTest.check(
            List.of(SOURCE + source, "scalacopt=-deprecation", "scalacopt=-Werror"));
    expect(log.contains(EXIT_FAILED), "werror exits 1", log);
    expect(log.contains(WARNING), "warning kept", log);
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

  static void unused(final Path dir) throws IOException {
    final Path source = write(dir, "unused/U.scala", UNUSED_SOURCE);
    final String log = ScalacCheckTest.check(List.of(SOURCE + source, "scalacopt=-Wunused:_"));
    expect(log.contains(EXIT_OK), "unused code does not fail", log);
    expect(occurrences(log, WARNING) == 2, "one import and one private val", log);
    expect(log.contains("Unused import"), "unused import reported", log);
    expect(log.contains("is never used"), "unused private val reported", log);
  }

  static void unusedOverridesInfo(final Path dir) throws IOException {
    final Path source = write(dir, "unused_info/U.scala", UNUSED_SOURCE);
    final String log =
        ScalacCheckTest.check(
            List.of(
                SOURCE + source,
                "scalacopt=-Wunused:_",
                "scalacopt=-Wconf:cat=unused:info",
                "scalacopt=-Wconf:cat=unused:w"));
    expect(occurrences(log, WARNING) == 2, "last -Wconf keeps warnings", log);
  }

  /** The guards. */
  private static final List<String> GUARD_SOURCES =
      List.of(
          "scalacopt=-Wvalue-discard",
          "scalacopt=-Wnonunit-statement",
          "scalacopt=-Xlint:missing-interpolator,nonlocal-return",
          "scalacopt=-Werror");

  static void guard(final Path dir, final String name, final String body, final String message)
      throws IOException {
    final Path source = write(dir, "guards/" + name + ".scala", body);
    final List<String> request = new ArrayList<>(GUARD_SOURCES);
    request.add(SOURCE + source);
    final String log = ScalacCheckTest.check(request);
    expect(log.contains(EXIT_FAILED), name + " fails under -Werror", log);
    expect(log.contains(message), name + " reported", log);
  }

  static void guards(final Path dir) throws IOException {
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
}
