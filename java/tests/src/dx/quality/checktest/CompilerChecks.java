package dx.quality.checktest;

import static dx.quality.checktest.CheckTestSupport.EXIT_FAILED;
import static dx.quality.checktest.CheckTestSupport.EXIT_OK;
import static dx.quality.checktest.CheckTestSupport.NO_DIAGNOSTICS;
import static dx.quality.checktest.CheckTestSupport.SOURCE;
import static dx.quality.checktest.CheckTestSupport.expect;
import static dx.quality.checktest.CheckTestSupport.with;
import static dx.quality.checktest.CheckTestSupport.write;

import java.io.IOException;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.regex.Pattern;

/** Compiler flag and plugin checks the javac, kotlinc, scalac and scala3 check tests share. */
public final class CompilerChecks {
  /** Separates the strict flags. */
  private static final Pattern SPACES = Pattern.compile(" +");

  private CompilerChecks() {}

  /** One check run over request lines, returning the rendered log. */
  @FunctionalInterface
  public interface Check {
    /** Runs the check on {@code request}. */
    String run(List<String> request) throws IOException;
  }

  /** The {@code STRICT_FLAGS} environment variable as one {@code <prefix>=<flag>} line each. */
  public static List<String> strictFlags(final String prefix) {
    final String flags = System.getenv("STRICT_FLAGS");
    if (flags == null || flags.isBlank()) {
      throw new AssertionError("STRICT_FLAGS is not set");
    }
    final List<String> lines = new ArrayList<>();
    for (final String flag : SPACES.splitAsStream(flags.trim()).toList()) {
      lines.add(prefix + "=" + flag);
    }
    return lines;
  }

  /**
   * Runs the strict flags over a clean and a dirty fixture.
   *
   * <p>The clean one must pass with no diagnostics, which also fails on a flag the compiler does
   * not know or has deprecated. The dirty one must fail with {@code message}, and that run must not
   * complain about a flag either.
   */
  public static void strictFlagsCheck(
      final Check check,
      final String prefix,
      final Path dir,
      final String extension,
      final String clean,
      final String dirty,
      final String message)
      throws IOException {
    final List<String> flags = strictFlags(prefix);
    final Path cleanFile = write(dir, "strict_clean/Clean." + extension, clean);
    final String okLog = check.run(with(List.of(SOURCE + cleanFile), flags));
    expect(okLog.contains(EXIT_OK), "strict flags accept clean code", okLog);
    expect(okLog.contains(NO_DIAGNOSTICS), "strict flags report nothing on clean code", okLog);
    final Path bad = write(dir, "strict_dirty/Dirty." + extension, dirty);
    final String badLog = check.run(with(List.of(SOURCE + bad), flags));
    expect(badLog.contains(EXIT_FAILED), "strict flags fail dirty code", badLog);
    expect(badLog.contains(message), "dirty code reports " + message, badLog);
    final String lower = badLog.toLowerCase(Locale.ROOT);
    for (final String complaint :
        List.of("bad option", "unknown option", "invalid flag", "unrecognized", "deprecated")) {
      expect(!lower.contains(complaint), "no flag complaint: " + complaint, badLog);
    }
  }

  /** The runfiles path an environment variable names. */
  public static String runfile(final String variable) {
    final String path = System.getenv(variable);
    if (path == null || path.isBlank()) {
      throw new AssertionError(variable + " is not set");
    }
    return Path.of(System.getenv("TEST_SRCDIR"), path).toString();
  }

  /**
   * Runs the shipped wartremover config over a clean fixture, a bug fixture and a style fixture.
   *
   * <p>The bug and style fixtures must fail. The environment names the plugin jar ({@code
   * WARTREMOVER_JAR}) and the config file ({@code WARTS_CONFIG}); {@code extras} is the file of
   * this Scala major.
   */
  public static void wartremoverCheck(
      final Check check,
      final Path dir,
      final String extras,
      final String clean,
      final String bug,
      final String style)
      throws IOException {
    final List<String> request =
        List.of(
            "plugin=" + runfile("WARTREMOVER_JAR"),
            "warts=" + runfile("WARTS_CONFIG"),
            "warts=" + runfile(extras));
    final Path cleanFile = write(dir, "wart/clean/Clean.scala", clean);
    String log = check.run(with(List.of(SOURCE + cleanFile), request));
    expect(log.contains(EXIT_OK), "warts accept clean code", log);
    expect(log.contains(NO_DIAGNOSTICS), "warts are silent on clean code", log);
    for (final String[] row : new String[][] {{"bug", bug, "Null"}, {"style", style, "Var"}}) {
      final Path bad = write(dir, "wart/" + row[0] + "/Dirty.scala", row[1]);
      log = check.run(with(List.of(SOURCE + bad), request));
      expect(log.contains(EXIT_FAILED), "warts fail the " + row[0] + " fixture", log);
      expect(log.contains(row[2]), "warts name the " + row[2] + " wart", log);
    }
    final Path bogus = write(dir, "wart_bogus/warts.txt", "NoSuchWart\n");
    final Path bogusOk = write(dir, "wart_bogus/Clean.scala", clean);
    String failure;
    try {
      failure =
          check.run(
              List.of(SOURCE + bogusOk, "plugin=" + runfile("WARTREMOVER_JAR"), "warts=" + bogus));
    } catch (IOException err) {
      failure = "failed: " + err.getMessage();
    }
    expect(
        failure.startsWith("failed: ") || failure.contains(EXIT_FAILED),
        "a wart name that does not load fails the check",
        failure);
  }
}
