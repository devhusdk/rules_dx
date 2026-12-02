package dx.quality.checktest;

import java.io.IOException;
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
