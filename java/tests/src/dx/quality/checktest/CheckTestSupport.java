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
import java.util.function.Predicate;
import java.util.regex.Pattern;
import java.util.zip.ZipEntry;
import java.util.zip.ZipOutputStream;

/** Helpers the javac, kotlinc, scalac and scala3 check tests share. */
public final class CheckTestSupport {
  /** The request line prefix of one source file. */
  public static final String SOURCE = "source=";

  /** The log marker of a passing check. */
  public static final String EXIT_OK = "\"exit\":0";

  /** The log marker of a failing check. */
  public static final String EXIT_FAILED = "\"exit\":1";

  /** The log marker of a check with no diagnostics. */
  public static final String NO_DIAGNOSTICS = "\"diagnostics\":[]";

  /** Separates the jars of one argument. */
  private static final Pattern SPACE = Pattern.compile(" ");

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

  /** The log a build action wrote for {@code name}, one of the {@code CHECK_LOGS} files. */
  public static String log(final String name) throws IOException {
    final String logs = System.getenv("CHECK_LOGS");
    if (logs == null || logs.isBlank()) {
      throw new AssertionError("CHECK_LOGS is not set");
    }
    for (final String path : SPACE.splitAsStream(logs).toList()) {
      if (path.endsWith("/" + name + ".json")) {
        return Files.readString(Path.of(System.getenv("TEST_SRCDIR"), path));
      }
    }
    throw new AssertionError("no log for " + name + " in " + logs);
  }

  /** Whether {@code log} names the {@code source} of {@code name} relative to the action's root. */
  public static boolean namesRelative(final String log, final String name, final String source) {
    return Pattern.compile(
            "\"file\":\"bazel-out/[^\"]*/" + Pattern.quote(name + "/" + source) + "\"")
        .matcher(log)
        .find();
  }

  /** Counts non-overlapping occurrences of {@code what}. */
  public static int occurrences(final String text, final String what) {
    return text.split(Pattern.quote(what), -1).length - 1;
  }

  /** The {@code compiler=} lines for runfiles jars, plus {@code classpath=} for libraries. */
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
