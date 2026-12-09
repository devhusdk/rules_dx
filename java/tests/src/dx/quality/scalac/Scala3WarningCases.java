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
import java.util.List;
import java.util.Locale;

/** Warning cases of {@link Scala3CheckTest}. */
final class Scala3WarningCases {
  private Scala3WarningCases() {}

  static void wartremover(final Path dir) throws IOException {
    CompilerChecks.wartremoverCheck(
        Scala3CheckTest::check,
        dir,
        "WARTS_SCALA3",
        "object Clean { def f: Int = 1 }\n",
        "object Bug { val x: String = null }\n",
        "object Style { var n: Int = 0 }\n");
  }

  static void strictFlags(final Path dir) throws IOException {
    CompilerChecks.strictFlagsCheck(
        Scala3CheckTest::check,
        "scalacopt",
        dir,
        "scala",
        "object Clean { def f: Int = 1 }\n",
        "import scala.collection.mutable\nobject Dirty { def f: Int = 1 }\n",
        "nused");
    final Path deprecated = write(dir, "strict_deprecated/D.scala", DEPRECATED);
    final String log =
        Scala3CheckTest.check(
            CheckTestSupport.with(
                List.of(SOURCE + deprecated), CompilerChecks.strictFlags("scalacopt")));
    expect(log.contains(EXIT_FAILED), "strict flags fail deprecated use", log);
    expect(log.contains("is deprecated"), "deprecated use is reported in full", log);
    CompilerChecks.strictFlagsCheck(
        Scala3CheckTest::check,
        "scalacopt",
        dir.resolve("feature"),
        "scala",
        "object Clean { def f: Int = 1 }\n",
        "object F:\n  implicit def asText(n: Int): String = n.toString\n",
        "implicitConversions");
  }

  /** The deprecated. */
  private static final String DEPRECATED =
      "object D:\n  @deprecated(\"no\", \"1\") def old: Int = 1\n  def g: Int = old\n";

  static void deprecation(final Path dir) throws IOException {
    final Path source = write(dir, "deprecation/D.scala", DEPRECATED);
    final String log = Scala3CheckTest.check(List.of(SOURCE + source, "scalacopt=-deprecation"));
    expect(log.contains(EXIT_OK), "warnings do not fail", log);
    expect(log.contains("\"severity\":\"warning\""), "deprecation warning", log);
    expect(log.contains("\"line\":3"), "warning line", log);
  }

  static void werror(final Path dir) throws IOException {
    final Path source = write(dir, "werror/D.scala", DEPRECATED);
    final String log =
        Scala3CheckTest.check(
            List.of(SOURCE + source, "scalacopt=-deprecation", "scalacopt=-Werror"));
    expect(log.contains(EXIT_FAILED), "werror exits 1", log);
    expect(log.contains("\"line\":3"), "the warning becomes an error at its line", log);
    expect(log.contains("\"severity\":\"error\""), "werror makes the warning an error", log);
  }

  static void unused(final Path dir) throws IOException {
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
    final String log = Scala3CheckTest.check(List.of(SOURCE + source, "scalacopt=-Wunused:all"));
    expect(log.contains(EXIT_OK), "unused code does not fail", log);
    expect(
        occurrences(log, "\"severity\":\"warning\"") == 2, "one import and one private val", log);
    expect(
        occurrences(log.toLowerCase(Locale.ROOT), "unused") >= 2,
        "both warnings mention unused",
        log);
  }

  static void guard(final Path dir, final String name, final String body) throws IOException {
    final Path source = write(dir, "guards/" + name + ".scala", body);
    final String log =
        Scala3CheckTest.check(
            List.of(
                SOURCE + source,
                "scalacopt=-Wvalue-discard",
                "scalacopt=-Wnonunit-statement",
                "scalacopt=-Werror"));
    expect(log.contains(EXIT_FAILED), name + " fails under -Werror", log);
    expect(log.contains("scala.concurrent.Future[Int]"), name + " reported", log);
  }

  static void guards(final Path dir) throws IOException {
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
}
