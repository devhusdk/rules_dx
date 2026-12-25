package dx.quality.scalac;

import static dx.quality.checktest.CheckTestSupport.SOURCE;
import static dx.quality.checktest.CheckTestSupport.expect;
import static dx.quality.checktest.CheckTestSupport.occurrences;
import static dx.quality.checktest.CheckTestSupport.with;
import static dx.quality.checktest.CheckTestSupport.write;
import static dx.quality.checktest.CompilerChecks.runfile;

import dx.quality.checktest.HeldInputs;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.regex.Pattern;

/** The case of both Scala compilers for the inputs a worker must not keep open. */
final class ScalacInputsCases {
  /** The request line prefix of one classpath jar. */
  private static final String CLASSPATH = "classpath=";

  /** Separates the jars of one environment variable. */
  private static final Pattern SPACE = Pattern.compile(" ");

  private ScalacInputsCases() {}

  /**
   * Checks a source that calls a macro, so that the compiler loads classes from the classpath, with
   * the wartremover plugin and the request lines {@code extra}. Returns the log.
   */
  static String inputsAreReleased(final Path dir, final List<String> jars, final List<String> extra)
      throws IOException {
    final Path held = Files.createDirectories(dir.resolve("held"));
    final Path source =
        write(held, "Held.scala", "object Held { def hello: String = macros.Hello.hello }\n");
    final List<String> request =
        List.of(
            SOURCE + source,
            CLASSPATH + runfile("MACROS_JAR"),
            "plugin=" + runfile("WARTREMOVER_JAR"),
            "warts=" + runfile("WARTS_CONFIG"),
            "warts=" + runfile("WARTS_EXTRA"));
    return HeldInputs.releasedBy(ScalacCheck::check, held, with(with(request, extra), jars));
  }

  /**
   * Checks a source that uses one of its two dependencies and a jar behind them, so the dependency
   * analyzer has to find the jars of its options among those the compiler opened.
   */
  static void dependenciesAreMatched(final Path dir, final List<String> jars) throws IOException {
    final Path held = Files.createDirectories(dir.resolve("dependencies"));
    final String used = runfile("USED_JAR");
    final String missing = runfile("MISSING_JAR");
    final String unused = Files.copy(Path.of(used), held.resolve("Unused.jar")).toString();
    final List<String> paths = List.of(used, unused, missing);
    final List<String> request = new ArrayList<>();
    paths.forEach(path -> request.add(CLASSPATH + path));
    final Path source =
        write(held, "Uses.scala", "object Uses { def f: Int = Used.f(Missing.f(1)) }\n");
    request.add(SOURCE + source);
    SPACE
        .splitAsStream(System.getenv("ANALYZER_JARS"))
        .map(jar -> "analyzer=" + Path.of(System.getenv("TEST_SRCDIR"), jar))
        .forEach(request::add);
    request.add("direct=" + used + "\t//:used");
    request.add("direct=" + unused + "\t//:unused");
    for (final String option :
        List.of(
            "unused-deps-mode:warn",
            "strict-deps-mode:warn",
            "dependency-tracking-method:ast",
            "current-target://:uses",
            "indirect-jars:" + String.join(";", paths),
            "indirect-targets://:used;//:unused;//:missing",
            "unused-deps-ignored-targets://:library")) {
      request.add("scalacopt=-P:dependency-analyzer:" + option);
    }
    final String log = inputsAreReleased(dir, jars, request);
    expect(
        occurrences(log, ScalacCheck.UNUSED_DEP_CODE) == 1 && log.contains("Target '//:unused'"),
        "only the unused dependency is reported as unused",
        log);
    expect(
        occurrences(log, ScalacCheck.MISSING_DEP_CODE) == 1 && log.contains("Target '//:missing'"),
        "only the undeclared dependency is reported as missing",
        log);
  }
}
