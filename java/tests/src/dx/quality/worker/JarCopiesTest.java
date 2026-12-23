package dx.quality.worker;

import static dx.quality.checktest.CheckTestSupport.expect;
import static dx.quality.checktest.CheckTestSupport.write;

import java.io.BufferedReader;
import java.io.File;
import java.io.FileDescriptor;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Arrays;
import java.util.List;
import java.util.Map;
import java.util.Objects;

/** Tests for {@link JarCopies}. */
public final class JarCopiesTest {
  /** The digest of the first content of a jar. */
  static final String FIRST = "first";

  /** The request line prefix the tests use. */
  private static final String LINE = "classpath=";

  /** The jar of a request, below the directory of its test. */
  static final String JAR = "in/a.jar";

  private JarCopiesTest() {}

  /** Runs the tests, or a worker one of them starts and kills. */
  public static void main(final String[] args) throws IOException, InterruptedException {
    if (args.length > 0) {
      final JarCopies jars = JarCopies.in(Path.of(args[0]));
      try (OutputStream out = new FileOutputStream(FileDescriptor.out)) {
        out.write((copied(jars, args[1], FIRST) + "\n").getBytes(StandardCharsets.UTF_8));
        out.flush();
        System.in.read();
      }
      return;
    }
    final Path dir = Files.createTempDirectory("jar_copies_test").toRealPath();
    copiesFollowContentAndPath(Files.createDirectory(dir.resolve("content")));
    JarRequestCases.onlyWindowsCopies(Files.createDirectory(dir.resolve("host")));
    JarRequestCases.compilerOptionsNameCopies(Files.createDirectory(dir.resolve("options")));
    JarRequestCases.changedCompilersAreClosed(Files.createDirectory(dir.resolve("compiler")));
    JarRequestCases.jarsWithoutDigestsAreCopied(Files.createDirectory(dir.resolve("mapped")));
    onlyJarsAreCopied(Files.createDirectory(dir.resolve("inputs")));
    classPathsShareCopiesAcrossDirectories(Files.createDirectory(dir.resolve("classpath")));
    outputNamesTheOriginal(Files.createDirectory(dir.resolve("output")));
    endedWorkersAreSwept(Files.createDirectory(dir.resolve("ended")));
  }

  private static void copiesFollowContentAndPath(final Path dir) throws IOException {
    final JarCopies jars = JarCopies.in(dir);
    final Path jar = write(dir, JAR, FIRST);
    expect(jar.toFile().setReadOnly(), "the input is read-only, as Bazel's outputs are", "");
    final Path twin = write(dir, "in2/a.jar", FIRST);
    final Path copy = Path.of(copied(jars, jar.toString(), FIRST));
    expect(!copy.equals(jar) && copy.endsWith("a.jar"), "a copy keeps the name", copy.toString());
    expect(Files.isWritable(copy), "a copy can be deleted on Windows", copy.toString());
    expect(
        !Path.of(copied(jars, twin.toString(), FIRST)).equals(copy),
        "equal jars at two paths stay two jars",
        copy.toString());
    // Why: Windows deletes no read-only file.
    expect(jar.toFile().setWritable(true), "the input can be deleted", "");
    Files.delete(jar);
    expect(
        Path.of(copied(jars, jar.toString(), FIRST)).equals(copy),
        "a known content is not copied again",
        copy.toString());
    write(dir, JAR, "second");
    final Path changed = Path.of(copied(jars, jar.toString(), "2"));
    expect(
        Files.readString(changed).equals("second") && Files.readString(copy).equals(FIRST),
        "a changed jar gets its own copy",
        changed.toString());
  }

  private static void onlyJarsAreCopied(final Path dir) throws IOException {
    final Path jar = write(dir, "a.jar", FIRST);
    final List<String> lines =
        List.of("arg=" + jar, "source=" + write(dir, "A.java", ""), LINE + "gone.jar", "");
    expect(
        JarCopies.in(dir).request(lines, List.of(input(jar.toString(), FIRST))).equals(lines),
        "other lines stay as they are",
        lines.toString());
    final List<String> named = List.of(LINE + jar);
    expect(
        JarCopies.none().request(named, List.of(input(jar.toString(), FIRST))).equals(named),
        "a worker without copies opens the jar itself",
        named.toString());
  }

  private static void classPathsShareCopiesAcrossDirectories(final Path dir) throws IOException {
    final JarCopies jars = JarCopies.in(dir);
    final Path one = dir.resolve("one");
    final Path two = dir.resolve("two");
    final Path three = dir.resolve("three");
    final String first = jars.classpath(classpath(one, FIRST), one);
    expect(
        first.equals(jars.classpath(classpath(two, FIRST), two)),
        "equal jars in a new directory use the same copy",
        first);
    expect(
        first.endsWith(File.pathSeparator + "classes") && !first.contains(one.toString()),
        "a class path keeps its directories and names no jar of the request",
        first);
    expect(
        !first.equals(jars.classpath(classpath(three, "third"), three)),
        "a changed jar gets its own copy",
        first);
  }

  private static String classpath(final Path dir, final String body) throws IOException {
    return write(dir, "0-a.jar", body) + File.pathSeparator + "classes";
  }

  private static void outputNamesTheOriginal(final Path dir) throws IOException {
    final JarCopies jars = JarCopies.in(dir);
    final String jar = write(dir, JAR, FIRST).toString();
    final String copy = Path.of(copied(jars, jar, FIRST)).toString();
    final String text = "bad " + copy + ": " + JsonText.quote(copy) + " " + copy.replace('\\', '/');
    final String wanted = "bad " + jar + ": " + JsonText.quote(jar) + " " + jar.replace('\\', '/');
    final String restored =
        new String(jars.restored(text.getBytes(StandardCharsets.UTF_8)), StandardCharsets.UTF_8);
    expect(restored.equals(wanted), "every spelling is restored", restored);
    final Path spaced = write(dir, "in/a b.jar", FIRST);
    final String uri = Path.of(copied(jars, spaced.toString(), FIRST)).toUri().toString();
    expect(
        new String(jars.restored(uri.getBytes(StandardCharsets.UTF_8)), StandardCharsets.UTF_8)
            .equals(spaced.toUri().toString()),
        "a path that a URI encodes is restored",
        uri);
    final byte[] invalid = {(byte) 0xff, (byte) 0xc3};
    expect(
        Arrays.equals(
            jars.restored(joined(copy.getBytes(StandardCharsets.UTF_8), invalid)),
            joined(jar.getBytes(StandardCharsets.UTF_8), invalid)),
        "bytes that are not UTF-8 stay as they are",
        jar);
  }

  private static byte[] joined(final byte[] one, final byte[] two) {
    final byte[] all = Arrays.copyOf(one, one.length + two.length);
    System.arraycopy(two, 0, all, one.length, two.length);
    return all;
  }

  private static void endedWorkersAreSwept(final Path dir)
      throws IOException, InterruptedException {
    final Path jar = write(dir, JAR, FIRST);
    final Path copies = Files.createDirectory(dir.resolve("copies"));
    final Process worker =
        new ProcessBuilder(
                ProcessHandle.current().info().command().orElseThrow(),
                "-cp",
                System.getProperty("java.class.path"),
                JarCopiesTest.class.getName(),
                copies.toString(),
                jar.toString())
            .redirectError(ProcessBuilder.Redirect.INHERIT)
            .start();
    try (BufferedReader out = worker.inputReader(StandardCharsets.UTF_8)) {
      final Path copy = Path.of(Objects.requireNonNull(out.readLine()));
      JarCopies.in(copies);
      expect(Files.exists(copy), "a running worker keeps its copies", copy.toString());
      final Path directory = copies.resolve(copies.relativize(copy).getName(0));
      worker.destroyForcibly().waitFor();
      expect(Files.exists(copy), "a killed worker leaves its copies", copy.toString());
      JarCopies.in(copies);
      expect(Files.notExists(directory), "the next worker deletes them", "");
    }
  }

  static String copied(final JarCopies jars, final String jar, final String digest)
      throws IOException {
    return jars.request(List.of(LINE + jar), List.of(input(jar, digest)))
        .get(0)
        .substring(LINE.length());
  }

  static Map<String, String> input(final String path, final String digest) {
    return Map.of("path", path, "digest", digest);
  }
}
