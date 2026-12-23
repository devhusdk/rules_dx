package dx.quality.checktest;

import static dx.quality.checktest.CheckTestSupport.EXIT_OK;
import static dx.quality.checktest.CheckTestSupport.expect;

import dx.quality.worker.JsonText;
import dx.quality.worker.Worker;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.ArrayList;
import java.util.List;
import java.util.stream.Collectors;
import java.util.stream.Stream;

/**
 * Checks that a worker keeps no input of a request open. Bazel deletes them before the worker's
 * next request, and Windows deletes no file a process has open or mapped.
 */
public final class HeldInputs {
  /** The requests one worker answers with the same paths, as a cached jar would serve the next. */
  private static final int REQUESTS = 2;

  private HeldInputs() {}

  /**
   * Has one worker run {@code check} on {@code request} twice, with a copy of every jar but the
   * compiler's, and expects it to hold none of the copies after either.
   */
  public static void releasedBy(
      final Worker.Check check, final Path dir, final List<String> request) throws IOException {
    final Path inputs = Files.createDirectories(dir.resolve("inputs")).toRealPath();
    final Path log = dir.resolve("log.json");
    for (int i = 0; i < REQUESTS; i++) {
      expectAnswer(check, log, staged(request, inputs));
      release(ProcessHandle.current().pid(), inputs);
    }
  }

  private static void expectAnswer(
      final Worker.Check check, final Path log, final List<String> request) throws IOException {
    final List<String> lines = new ArrayList<>(request);
    lines.add("output=" + log);
    final ByteArrayOutputStream bytes = new ByteArrayOutputStream();
    Worker.serve(
        "held_inputs",
        new ByteArrayInputStream(message(lines).getBytes(StandardCharsets.UTF_8)),
        bytes,
        check);
    final String answer = bytes.toString(StandardCharsets.UTF_8);
    expect(answer.contains("\"exitCode\":0"), "the worker answers", answer);
    final String found = Files.readString(log);
    expect(found.contains(EXIT_OK), "the check passes", found);
  }

  /** A work request with {@code lines} as its arguments. */
  public static String message(final List<String> lines) {
    return lines.stream()
        .map(JsonText::quote)
        .collect(Collectors.joining(",", "{\"arguments\":[", "]}\n"));
  }

  /** Expects {@code process} to hold no file under {@code inputs}, then deletes them. */
  public static void release(final long process, final Path inputs) throws IOException {
    final List<String> held = held(Path.of("/proc", String.valueOf(process)), inputs);
    expect(held.isEmpty(), "no input is open after its request", held.toString());
    final List<Path> files;
    try (Stream<Path> walk = Files.walk(inputs)) {
      files = walk.filter(Files::isRegularFile).toList();
    }
    expect(!files.isEmpty(), "the request had inputs", inputs.toString());
    for (final Path file : files) {
      Files.delete(file);
    }
  }

  private static List<String> held(final Path process, final Path inputs) throws IOException {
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
    return held.stream().filter(name -> name.contains(inputs.toString())).toList();
  }

  private static List<String> staged(final List<String> request, final Path inputs)
      throws IOException {
    final List<String> lines = new ArrayList<>();
    for (final String line : request) {
      if (line.startsWith("compiler=") || !line.endsWith(".jar")) {
        lines.add(line);
      } else {
        final int value = line.indexOf('=') + 1;
        final Path jar = Path.of(line.substring(value));
        lines.add(
            line.substring(0, value) + stage(jar, inputs.resolve(String.valueOf(lines.size()))));
      }
    }
    return lines;
  }

  /** Copies {@code file} to {@code directory} as Bazel stages an input, and returns the copy. */
  public static Path stage(final Path file, final Path directory) throws IOException {
    return Files.copy(
        file,
        Files.createDirectories(directory).resolve(file.getFileName()),
        StandardCopyOption.COPY_ATTRIBUTES);
  }
}
