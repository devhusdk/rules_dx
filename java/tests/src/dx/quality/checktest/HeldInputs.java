package dx.quality.checktest;

import static dx.quality.checktest.CheckTestSupport.EXIT_OK;
import static dx.quality.checktest.CheckTestSupport.expect;

import dx.quality.worker.JarCopies;
import dx.quality.worker.JsonText;
import dx.quality.worker.Worker;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.regex.Pattern;
import java.util.stream.Collectors;
import java.util.stream.Stream;

/**
 * Checks that a worker keeps no input of a request open. Bazel deletes them before the worker's
 * next request, and Windows deletes no file a process has open or mapped.
 */
public final class HeldInputs {
  /** The requests one worker answers with the same paths, as a cached jar would serve the next. */
  private static final int REQUESTS = 2;

  /** The name prefix of a worker's directory of copies, which no output names. */
  public static final String COPIES = "dx-worker-jars-";

  /** Separates the jars of one request line. */
  private static final Pattern TAB = Pattern.compile("\t");

  private HeldInputs() {}

  /**
   * Has one worker run {@code check} on {@code request} twice, with every jar staged as an input,
   * and expects it to hold none of them after either and to name none of its own copies. Returns
   * its last log.
   */
  public static String releasedBy(
      final Worker.Check check, final Path dir, final List<String> request) throws IOException {
    final Path inputs = Files.createDirectories(dir.resolve("inputs")).toRealPath();
    final Path log = dir.resolve("log.json");
    final Path copies = Files.createDirectories(dir.resolve("copies"));
    final JarCopies jars = JarCopies.in(copies);
    String found = "";
    for (int i = 0; i < REQUESTS; i++) {
      expectAnswer(check, jars, log, staged(request, inputs));
      found = Files.readString(log);
      expect(!found.contains(COPIES), "the log names the inputs", found);
      release(ProcessHandle.current().pid(), inputs);
    }
    return found;
  }

  private static void expectAnswer(
      final Worker.Check check, final JarCopies jars, final Path log, final List<String> request)
      throws IOException {
    final List<String> lines = new ArrayList<>(request);
    lines.add("output=" + log);
    final ByteArrayOutputStream bytes = new ByteArrayOutputStream();
    Worker.serve(
        "held_inputs",
        new ByteArrayInputStream(message(lines).getBytes(StandardCharsets.UTF_8)),
        bytes,
        jars,
        check);
    final String answer = bytes.toString(StandardCharsets.UTF_8);
    expect(answer.contains("\"exitCode\":0"), "the worker answers", answer);
    final String found = Files.readString(log);
    expect(found.contains(EXIT_OK), "the check passes", found);
  }

  /** A work request with {@code lines} as its arguments and the jars they name as its inputs. */
  public static String message(final List<String> lines) {
    final String inputs =
        lines.stream()
            .filter(line -> !line.startsWith("arg="))
            .flatMap(line -> TAB.splitAsStream(line.substring(line.indexOf('=') + 1)))
            .filter(path -> path.endsWith(".jar") && !path.startsWith("-"))
            .map(path -> "{\"path\":" + JsonText.quote(path) + ",\"digest\":\"same\"}")
            .collect(Collectors.joining(",", "\"inputs\":[", "]"));
    return lines.stream()
        .map(JsonText::quote)
        .collect(Collectors.joining(",", "{\"arguments\":[", "]," + inputs + "}\n"));
  }

  /** Expects {@code process} to hold no file under {@code inputs}, then deletes them. */
  public static void release(final long process, final Path inputs) throws IOException {
    final List<Path> files;
    try (Stream<Path> walk = Files.walk(inputs)) {
      files = walk.filter(Files::isRegularFile).toList();
    }
    final List<String> names = new ArrayList<>(List.of(inputs.toString()));
    for (final Path file : files) {
      names.add(file.toRealPath().toString());
    }
    final List<String> held = held(Path.of("/proc", String.valueOf(process)), names);
    expect(held.isEmpty(), "no input is open after its request", held.toString());
    expect(!files.isEmpty(), "the request had inputs", inputs.toString());
    for (final Path file : files) {
      Files.delete(file);
    }
  }

  private static List<String> held(final Path process, final List<String> names)
      throws IOException {
    final Path handles = process.resolve("fd");
    if (!Files.isDirectory(handles)) {
      return List.of();
    }
    final List<String> held = new ArrayList<>(Files.readAllLines(process.resolve("maps")));
    try (Stream<Path> open = Files.list(handles)) {
      for (final Path handle : open.toList()) {
        if (Files.exists(handle)) {
          held.add(Files.readSymbolicLink(handle).toString());
        }
      }
    }
    return held.stream().filter(open -> names.stream().anyMatch(open::contains)).toList();
  }

  /** The {@code request} with every jar that a line of its own names staged, wherever it is. */
  private static List<String> staged(final List<String> request, final Path inputs)
      throws IOException {
    final Map<String, String> jars = new ConcurrentHashMap<>();
    for (final String line : request) {
      final String jar = line.substring(line.indexOf('=') + 1);
      if (jar.endsWith(".jar") && !jar.startsWith("-") && !jars.containsKey(jar)) {
        jars.put(jar, link(Path.of(jar), inputs.resolve(String.valueOf(jars.size()))).toString());
      }
    }
    return request.stream().map(line -> renamed(line, jars)).toList();
  }

  private static String renamed(final String line, final Map<String, String> jars) {
    String renamed = line;
    for (final Map.Entry<String, String> jar : jars.entrySet()) {
      renamed = renamed.replace(jar.getKey(), jar.getValue());
    }
    return renamed;
  }

  /**
   * Links {@code file} into {@code directory}, as a compiler is too large to copy for each request.
   * Windows gets a copy: there the test is that the file itself can be deleted.
   */
  private static Path link(final Path file, final Path directory) throws IOException {
    if (System.getProperty("os.name").startsWith("Windows")) {
      return stage(file, directory);
    }
    return Files.createSymbolicLink(
        Files.createDirectories(directory).resolve(file.getFileName()), file.toRealPath());
  }

  /** Copies {@code file} to {@code directory} as Bazel stages an input, and returns the copy. */
  public static Path stage(final Path file, final Path directory) throws IOException {
    final Path staged = Files.createDirectories(directory).resolve(file.getFileName());
    // Why: a copy of the file itself would keep the read-only flag of Bazel's outputs, and Windows
    // would refuse to delete it whether or not it is open.
    try (InputStream in = Files.newInputStream(file)) {
      Files.copy(in, staged);
    }
    return Files.setLastModifiedTime(staged, Files.getLastModifiedTime(file));
  }
}
