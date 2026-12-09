package dx.quality.checktest;

import java.io.FileDescriptor;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.function.Function;
import java.util.function.Predicate;
import java.util.regex.Pattern;
import java.util.zip.ZipEntry;
import java.util.zip.ZipOutputStream;

/** Helpers the javac, kotlinc, scalac and scala3 check tests share. */
public final class CheckTestSupport {
  private static final Pattern SPACE = Pattern.compile(" ");
  private static final Pattern SPACES = Pattern.compile(" +");

  private CheckTestSupport() {}

  /** One test case. */
  @FunctionalInterface
  public interface Case {
    /** Runs the case. */
    void run() throws IOException;
  }

  /** Runs the cases whose position modulo {@code TEST_TOTAL_SHARDS} is {@code TEST_SHARD_INDEX}. */
  public static void runShard(final Case... cases) throws IOException {
    final String total = System.getenv("TEST_TOTAL_SHARDS");
    final String index = System.getenv("TEST_SHARD_INDEX");
    final String status = System.getenv("TEST_SHARD_STATUS_FILE");
    final int count = total == null ? 1 : Integer.parseInt(total);
    final int mine = index == null ? 0 : Integer.parseInt(index);
    if (status != null) {
      Files.write(Path.of(status), new byte[0]);
    }
    for (int i = 0; i < cases.length; i++) {
      if (i % count == mine) {
        cases[i].run();
      }
    }
  }

  /** Writes a file under {@code dir}, creating its parents. */
  public static Path write(final Path dir, final String name, final String body)
      throws IOException {
    final Path path = dir.resolve(name);
    final Path parent = path.getParent();
    if (parent != null) {
      Files.createDirectories(parent);
    }
    Files.writeString(path, body);
    return path;
  }

  /** Fails with the log when the condition does not hold. */
  public static void expect(final boolean condition, final String what, final String log) {
    if (!condition) {
      throw new AssertionError(what + "; log: " + log);
    }
  }

  /** Counts non-overlapping occurrences of {@code what}. */
  public static int occurrences(final String text, final String what) {
    return text.split(Pattern.quote(what), -1).length - 1;
  }

  /**
   * Turns runfiles jar paths into {@code compiler=} request lines.
   *
   * <p>A jar whose runfiles path matches {@code isLibrary} is also put on the {@code classpath=}.
   */
  public static List<String> compilerRequest(
      final List<String> args, final Predicate<String> isLibrary) {
    final String runfiles = System.getenv("TEST_SRCDIR");
    final List<String> request = new ArrayList<>();
    for (final String arg : args) {
      for (final String part : SPACE.splitAsStream(arg).toList()) {
        final String path = Path.of(runfiles, part).toString();
        request.add("compiler=" + path);
        if (isLibrary.test(part)) {
          request.add("classpath=" + path);
        }
      }
    }
    return request;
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
      final Function<List<String>, String> check,
      final String prefix,
      final Path dir,
      final String extension,
      final String clean,
      final String dirty,
      final String message)
      throws IOException {
    final List<String> flags = strictFlags(prefix);
    final Path cleanFile = write(dir, "strict_clean/Clean." + extension, clean);
    final String okLog = check.apply(with(List.of("source=" + cleanFile), flags));
    expect(okLog.contains("\"exit\":0"), "strict flags accept clean code", okLog);
    expect(
        okLog.contains("\"diagnostics\":[]"), "strict flags report nothing on clean code", okLog);
    final Path bad = write(dir, "strict_dirty/Dirty." + extension, dirty);
    final String badLog = check.apply(with(List.of("source=" + bad), flags));
    expect(badLog.contains("\"exit\":1"), "strict flags fail dirty code", badLog);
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
      final Function<List<String>, String> check,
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
    String log = check.apply(with(List.of("source=" + cleanFile), request));
    expect(log.contains("\"exit\":0"), "warts accept clean code", log);
    expect(log.contains("\"diagnostics\":[]"), "warts are silent on clean code", log);
    for (final String[] row : new String[][] {{"bug", bug, "Null"}, {"style", style, "Var"}}) {
      final Path bad = write(dir, "wart/" + row[0] + "/Dirty.scala", row[1]);
      log = check.apply(with(List.of("source=" + bad), request));
      expect(log.contains("\"exit\":1"), "warts fail the " + row[0] + " fixture", log);
      expect(log.contains(row[2]), "warts name the " + row[2] + " wart", log);
    }
    final Path bogus = write(dir, "wart_bogus/warts.txt", "NoSuchWart\n");
    final Path bogusOk = write(dir, "wart_bogus/Clean.scala", clean);
    String failure;
    try {
      failure =
          check.apply(
              List.of(
                  "source=" + bogusOk, "plugin=" + runfile("WARTREMOVER_JAR"), "warts=" + bogus));
    } catch (RuntimeException err) {
      failure = "failed: " + err.getMessage();
    }
    expect(
        failure.startsWith("failed: ") || failure.contains("\"exit\":1"),
        "a wart name that does not load fails the check",
        failure);
  }

  /** Returns {@code request} followed by {@code extra}. */
  public static List<String> with(final List<String> request, final List<String> extra) {
    final List<String> all = new ArrayList<>(request);
    all.addAll(extra);
    return all;
  }

  /** Writes {@code dir/gen.srcjar} holding one entry. */
  public static Path writeSrcjar(final Path dir, final String entry, final String body)
      throws IOException {
    final Path jar = dir.resolve("gen.srcjar");
    try (ZipOutputStream zip = new ZipOutputStream(Files.newOutputStream(jar))) {
      zip.putNextEntry(new ZipEntry(entry));
      zip.write(body.getBytes(StandardCharsets.UTF_8));
      zip.closeEntry();
    }
    return jar;
  }

  /** Prints the success marker on standard output. */
  public static void ok() {
    try (PrintStream out =
        new PrintStream(
            new FileOutputStream(FileDescriptor.out),
            /* autoFlush= */ true,
            StandardCharsets.UTF_8)) {
      out.println("ok");
    }
  }
}
