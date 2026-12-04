package dx.quality.checktest;

import java.io.IOException;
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
  private CheckTestSupport() {}

  /** Writes a file under {@code dir}, creating its parents. */
  public static Path write(Path dir, String name, String body) throws IOException {
    Path path = dir.resolve(name);
    Path parent = path.getParent();
    if (parent != null) {
      Files.createDirectories(parent);
    }
    Files.writeString(path, body);
    return path;
  }

  /** Fails with the log when the condition does not hold. */
  public static void expect(boolean condition, String what, String log) {
    if (!condition) {
      throw new AssertionError(what + "; log: " + log);
    }
  }

  /** Counts non-overlapping occurrences of {@code what}. */
  public static int occurrences(String text, String what) {
    return text.split(Pattern.quote(what), -1).length - 1;
  }

  /**
   * Turns runfiles jar paths into {@code compiler=} request lines.
   *
   * <p>A jar whose runfiles path matches {@code isLibrary} is also put on the {@code classpath=}.
   */
  public static List<String> compilerRequest(String[] args, Predicate<String> isLibrary) {
    String runfiles = System.getenv("TEST_SRCDIR");
    List<String> request = new ArrayList<>();
    for (String arg : args) {
      for (String part : arg.split(" ")) {
        String path = Path.of(runfiles, part).toString();
        request.add("compiler=" + path);
        if (isLibrary.test(part)) {
          request.add("classpath=" + path);
        }
      }
    }
    return request;
  }

  /** The {@code STRICT_FLAGS} environment variable as one {@code <prefix>=<flag>} line each. */
  public static List<String> strictFlags(String prefix) {
    String flags = System.getenv("STRICT_FLAGS");
    if (flags == null || flags.isBlank()) {
      throw new AssertionError("STRICT_FLAGS is not set");
    }
    List<String> lines = new ArrayList<>();
    for (String flag : flags.trim().split(" +")) {
      lines.add(prefix + "=" + flag);
    }
    return lines;
  }

  /**
   * Runs the strict tier's flags over a clean and a dirty fixture.
   *
   * <p>The clean one must pass with no diagnostics, which also fails on a flag the compiler does
   * not know or has deprecated. The dirty one must fail with {@code message}, and that run must not
   * complain about a flag either.
   */
  public static void strictFlagsCheck(
      Function<List<String>, String> check,
      String prefix,
      Path dir,
      String extension,
      String clean,
      String dirty,
      String message)
      throws IOException {
    List<String> flags = strictFlags(prefix);
    Path ok = write(dir, "strict_clean/Clean." + extension, clean);
    String okLog = check.apply(with(List.of("source=" + ok), flags));
    expect(okLog.contains("\"exit\":0"), "strict flags accept clean code", okLog);
    expect(
        okLog.contains("\"diagnostics\":[]"), "strict flags report nothing on clean code", okLog);
    Path bad = write(dir, "strict_dirty/Dirty." + extension, dirty);
    String badLog = check.apply(with(List.of("source=" + bad), flags));
    expect(badLog.contains("\"exit\":1"), "strict flags fail dirty code", badLog);
    expect(badLog.contains(message), "dirty code reports " + message, badLog);
    String lower = badLog.toLowerCase(Locale.ROOT);
    for (String complaint :
        List.of("bad option", "unknown option", "invalid flag", "unrecognized", "deprecated")) {
      expect(!lower.contains(complaint), "no flag complaint: " + complaint, badLog);
    }
  }

  /** The runfiles path an environment variable names. */
  public static String runfile(String variable) {
    String path = System.getenv(variable);
    if (path == null || path.isBlank()) {
      throw new AssertionError(variable + " is not set");
    }
    return Path.of(System.getenv("TEST_SRCDIR"), path).toString();
  }

  /**
   * Runs the wartremover tiers over a clean fixture, a bug fixture and a style fixture.
   *
   * <p>Standard is WartRemover's default, which enables no warts, so only the strict tier fails the
   * bug and style fixtures. The environment names the plugin jar ({@code WARTREMOVER_JAR}) and the
   * tier files; {@code extras} is the strict file of this Scala major.
   */
  public static void wartremoverCheck(
      Function<List<String>, String> check,
      Path dir,
      String extras,
      String clean,
      String bug,
      String style)
      throws IOException {
    for (String tier : List.of("standard", "strict")) {
      boolean strict = tier.equals("strict");
      List<String> request = new ArrayList<>();
      request.add("plugin=" + runfile("WARTREMOVER_JAR"));
      request.add("warts=" + runfile("WARTS_" + tier.toUpperCase(Locale.ROOT)));
      if (strict) {
        request.add("warts=" + runfile(extras));
      }
      Path ok = write(dir, "wart_" + tier + "/clean/Clean.scala", clean);
      String log = check.apply(with(List.of("source=" + ok), request));
      expect(log.contains("\"exit\":0"), tier + " warts accept clean code", log);
      expect(log.contains("\"diagnostics\":[]"), tier + " warts are silent on clean code", log);
      Path bad = write(dir, "wart_" + tier + "/bug/Bug.scala", bug);
      log = check.apply(with(List.of("source=" + bad), request));
      expect(
          log.contains(strict ? "\"exit\":1" : "\"exit\":0"),
          tier + " warts " + (strict ? "fail" : "accept") + " a bug wart",
          log);
      expect(log.contains("Null") == strict, tier + " names the Null wart only when strict", log);
      Path odd = write(dir, "wart_" + tier + "/style/Style.scala", style);
      log = check.apply(with(List.of("source=" + odd), request));
      expect(
          log.contains(strict ? "\"exit\":1" : "\"exit\":0"),
          tier + " warts " + (strict ? "fail" : "accept") + " a style wart",
          log);
    }
    Path bogus = write(dir, "wart_bogus/warts.txt", "NoSuchWart\n");
    Path ok = write(dir, "wart_bogus/Clean.scala", clean);
    String failure;
    try {
      failure =
          check.apply(
              List.of("source=" + ok, "plugin=" + runfile("WARTREMOVER_JAR"), "warts=" + bogus));
    } catch (RuntimeException err) {
      failure = "failed: " + err.getMessage();
    }
    expect(
        failure.startsWith("failed: ") || failure.contains("\"exit\":1"),
        "a wart name that does not load fails the check",
        failure);
  }

  /** Returns {@code request} followed by {@code extra}. */
  public static List<String> with(List<String> request, List<String> extra) {
    List<String> all = new ArrayList<>(request);
    all.addAll(extra);
    return all;
  }

  /** Writes {@code dir/gen.srcjar} holding one entry. */
  public static Path writeSrcjar(Path dir, String entry, String body) throws IOException {
    Path jar = dir.resolve("gen.srcjar");
    try (ZipOutputStream zip = new ZipOutputStream(Files.newOutputStream(jar))) {
      zip.putNextEntry(new ZipEntry(entry));
      zip.write(body.getBytes(StandardCharsets.UTF_8));
      zip.closeEntry();
    }
    return jar;
  }
}
