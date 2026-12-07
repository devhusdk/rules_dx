package dx.quality.worker;

import java.io.BufferedReader;
import java.io.ByteArrayOutputStream;
import java.io.FileDescriptor;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.io.PrintStream;
import java.io.Reader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Objects;

/**
 * Shared entry point of the JVM check drivers, as a one-shot command or a Bazel persistent worker.
 *
 * <p>One-shot: {@code tool @params}. Worker: Bazel starts {@code tool --persistent_worker} and
 * sends JSON {@code WorkRequest}s on stdin whose {@code arguments} are the params file lines (Bazel
 * expands the trailing {@code @params} into the request). The actions declare a singleplex worker,
 * so requests arrive one at a time and, under {@code --worker_sandboxing}, the working directory is
 * the worker's sandbox.
 *
 * <p>Each request is a list of {@code key=value} lines with exactly one {@code output=PATH}; the
 * check's rendered log is written there. A check's own failure is a non-zero exit (one-shot) or a
 * non-zero {@code exitCode} (worker), never a crashed worker.
 */
public final class Worker {
  /** Whether the worker's print streams flush on every line. */
  private static final boolean AUTO_FLUSH = true;

  private Worker() {}

  /** One check run: the request lines without {@code output=}, returning the rendered log. */
  @FunctionalInterface
  public interface Check {
    /** Handles run. */
    String run(List<String> request) throws IOException;
  }

  /** Runs one check tool and returns its process exit code. */
  public static int run(final String name, final List<String> args, final Check check) {
    final PrintStream stderr = processStream(FileDescriptor.err);
    if (args.size() == 1 && Objects.equals(args.get(0), "--persistent_worker")) {
      try {
        serve(
            name, new FileInputStream(FileDescriptor.in), processStream(FileDescriptor.out), check);
      } catch (IOException | RuntimeException err) {
        stderr.println(name + ": worker stopped: " + err);
        return 1;
      }
      return 0;
    }
    if (args.size() != 1 || !args.get(0).startsWith("@")) {
      stderr.println(name + ": usage: " + name + " @params | --persistent_worker");
      return 1;
    }
    try {
      handle(Files.readAllLines(Path.of(args.get(0).substring(1)), StandardCharsets.UTF_8), check);
    } catch (IOException | RuntimeException err) {
      stderr.println(name + ": " + err);
      return 1;
    }
    return 0;
  }

  /** Answers work requests from {@code in} on {@code out} until {@code in} ends. */
  public static void serve(
      final String name, final InputStream input, final OutputStream out, final Check check)
      throws IOException {
    final Reader reader = new BufferedReader(new InputStreamReader(input, StandardCharsets.UTF_8));
    final ByteArrayOutputStream captured = new ByteArrayOutputStream();
    final PrintStream capture = new PrintStream(captured, AUTO_FLUSH, StandardCharsets.UTF_8);
    System.setOut(capture);
    System.setErr(capture);
    try {
      for (Object message = Json.read(reader); message != null; message = Json.read(reader)) {
        if (!(message instanceof Map<?, ?> request)) {
          throw new IOException("work request is not a JSON object");
        }
        captured.reset();
        final int exit = answer(name, request, capture, check);
        capture.flush();
        final String response =
            "{\"exitCode\":"
                + exit
                + ",\"output\":"
                + Json.quote(captured.toString(StandardCharsets.UTF_8))
                + ",\"requestId\":"
                + requestId(request)
                + "}\n";
        out.write(response.getBytes(StandardCharsets.UTF_8));
        out.flush();
      }
    } finally {
      System.setOut(processStream(FileDescriptor.out));
      System.setErr(processStream(FileDescriptor.err));
    }
  }

  private static int answer(
      final String name, final Map<?, ?> request, final PrintStream capture, final Check check) {
    final List<String> lines = new ArrayList<>();
    if (request.get("arguments") instanceof List<?> arguments) {
      for (final Object argument : arguments) {
        lines.add(String.valueOf(argument));
      }
    }
    try {
      handle(lines, check);
      return 0;
    } catch (IOException | RuntimeException err) {
      capture.println(name + ": " + err);
      return 1;
    }
  }

  private static long requestId(final Map<?, ?> request) {
    return request.get("requestId") instanceof Number number ? number.longValue() : 0;
  }

  private static PrintStream processStream(final FileDescriptor descriptor) {
    return new PrintStream(new FileOutputStream(descriptor), AUTO_FLUSH, StandardCharsets.UTF_8);
  }

  private static void handle(final List<String> lines, final Check check) throws IOException {
    String output = null;
    final List<String> request = new ArrayList<>();
    for (final String line : lines) {
      if (line.startsWith("output=")) {
        output = line.substring("output=".length());
      } else {
        request.add(line);
      }
    }
    if (output == null) {
      throw new IOException("request has no output= line");
    }
    Files.writeString(Path.of(output), check.run(request), StandardCharsets.UTF_8);
  }
}
