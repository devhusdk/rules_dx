package dx.quality.scalac;

import static dx.quality.checktest.CheckTestSupport.EXIT_FAILED;
import static dx.quality.checktest.CheckTestSupport.SOURCE;
import static dx.quality.checktest.CheckTestSupport.expect;
import static dx.quality.checktest.CheckTestSupport.occurrences;
import static dx.quality.checktest.CheckTestSupport.with;
import static dx.quality.checktest.CheckTestSupport.write;
import static dx.quality.checktest.CompilerChecks.runfile;

import dx.quality.checktest.HeldInputs;
import java.io.File;
import java.io.IOException;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.regex.Pattern;

/** The case of both Scala compilers for the inputs a worker must not keep open. */
final class ScalacInputsCases {
  /** The request line prefix of one compiler jar. */
  private static final String COMPILER = "compiler=";

  /** The request line prefix of one classpath jar. */
  private static final String CLASSPATH = "classpath=";

  /** Separates the jars of one environment variable. */
  private static final Pattern SPACE = Pattern.compile(" ");

  private ScalacInputsCases() {}

  /**
   * Checks a source that calls {@code macro}, so that the compiler loads classes from the
   * classpath, with the wartremover plugin and the request lines {@code extra}. Returns the log.
   */
  static String inputsAreReleased(
      final Path dir,
      final List<String> jars,
      final String main,
      final String macro,
      final List<String> extra)
      throws IOException {
    final Path held = Files.createDirectories(dir.resolve("held"));
    final Path source =
        write(held, "Held.scala", "object Held { def hello: String = macros.Hello.hello }\n");
    final List<String> request =
        List.of(
            SOURCE + source,
            CLASSPATH + jar(held, "macros", jars, main, macro),
            "plugin=" + runfile("WARTREMOVER_JAR"),
            "warts=" + runfile("WARTS_CONFIG"),
            "warts=" + runfile("WARTS_EXTRA"));
    return HeldInputs.releasedBy(ScalacCheck::check, held, with(with(request, extra), jars));
  }

  /**
   * Checks a source that uses one of its two dependencies and a jar behind them, so the dependency
   * analyzer has to find the jars of its options among those the compiler opened.
   */
  static void dependenciesAreMatched(
      final Path dir, final List<String> jars, final String main, final String macro)
      throws IOException {
    final Path held = Files.createDirectories(dir.resolve("dependencies"));
    final String used = jar(held, "Used", jars, main, function("Used")).toString();
    final String missing = jar(held, "Missing", jars, main, function("Missing")).toString();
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
    final String log = inputsAreReleased(dir, jars, main, macro, request);
    expect(
        occurrences(log, ScalacCheck.UNUSED_DEP_CODE) == 1 && log.contains("Target '//:unused'"),
        "only the unused dependency is reported as unused",
        log);
    expect(
        occurrences(log, ScalacCheck.MISSING_DEP_CODE) == 1 && log.contains("Target '//:missing'"),
        "only the undeclared dependency is reported as missing",
        log);
  }

  /** Checks that a wart name that does not load fails the check instead of being skipped. */
  static void bogusWartFails(final Path dir, final List<String> jars) throws IOException {
    final Path warts = write(dir, "wart_bogus/warts.txt", "NoSuchWart\n");
    final Path source = write(dir, "wart_bogus/Clean.scala", "object Clean { def f: Int = 1 }\n");
    String failure;
    try {
      failure =
          ScalacCheck.check(
              with(
                  List.of(
                      SOURCE + source, "plugin=" + runfile("WARTREMOVER_JAR"), "warts=" + warts),
                  jars));
    } catch (IOException err) {
      failure = "failed: " + err.getMessage();
    }
    expect(
        failure.startsWith("failed: ") || failure.contains(EXIT_FAILED),
        "a wart name that does not load fails the check",
        failure);
  }

  private static String function(final String name) {
    return "object " + name + " { def f(n: Int): Int = n }\n";
  }

  private static Path jar(
      final Path dir,
      final String name,
      final List<String> jars,
      final String main,
      final String source)
      throws IOException {
    final List<String> paths = new ArrayList<>();
    final List<URL> urls = new ArrayList<>();
    for (final String line : jars) {
      if (line.startsWith(COMPILER)) {
        paths.add(line.substring(COMPILER.length()));
        urls.add(Path.of(line.substring(COMPILER.length())).toUri().toURL());
      }
    }
    final Path jar = dir.resolve(name + ".jar");
    final String[] args = {
      "-classpath",
      String.join(File.pathSeparator, paths),
      "-d",
      jar.toString(),
      write(dir, name + ".scala", source).toString(),
    };
    try (URLClassLoader loader =
        URLClassLoader.newInstance(
            urls.toArray(new URL[0]), ClassLoader.getPlatformClassLoader())) {
      loader.loadClass(main).getMethod("process", String[].class).invoke(null, (Object) args);
    } catch (ReflectiveOperationException err) {
      throw new IOException("cannot compile " + name, err);
    }
    return jar;
  }
}
