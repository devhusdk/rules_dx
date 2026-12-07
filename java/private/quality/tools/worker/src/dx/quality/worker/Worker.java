package dx.quality.worker;

import java.io.BufferedReader;
import java.io.ByteArrayOutputStream;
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
  private Worker() {}

  /** One check run: the request lines without {@code output=}, returning the rendered log. */
  @FunctionalInterface
  public interface Check {
    /** Handles run. */
    String run(List<String> request) throws IOException;
  }

  /** Runs the program. */
  @SuppressWarnings({
    "PMD.CloseResource", // System.out is the process's stream, never ours to close
    "AvoidObjectArrays", // the entry point forwards main's args
    "SystemExitOutsideMain" // this is the shared main of the check tools
  })
  public static void main(final String name, final String[] args, final Check check) {
    if (args.length == 1 && Objects.equals(args[0], "--persistent_worker")) {
      // stdout carries the protocol; anything a compiler prints there would corrupt it.
      final PrintStream protocol = System.out;
      try {
        serve(name, System.in, protocol, check);
      } catch (IOException | RuntimeException err) {
        System.err.println(name + ": worker stopped: " + err);
        System.exit(1);
      }
      return;
    }
    try {
      if (args.length != 1 || !args[0].startsWith("@")) {
        throw new IOException("usage: " + name + " @params | --persistent_worker");
      }
      handle(Files.readAllLines(Path.of(args[0].substring(1)), StandardCharsets.UTF_8), check);
    } catch (IOException | RuntimeException err) {
      System.err.println(name + ": " + err);
      System.exit(1);
    }
  }

  /** Answers work requests from {@code in} on {@code out} until {@code in} ends. */
  @SuppressWarnings("PMD.CloseResource") // the process streams are restored, not closed
  public static void serve(
      final String name, final InputStream input, final OutputStream out, final Check check)
      throws IOException {
    final Reader reader = new BufferedReader(new InputStreamReader(input, StandardCharsets.UTF_8));
    final PrintStream stdout = System.out;
    final PrintStream stderr = System.err;
    while (true) {
      final Object message = Json.read(reader);
      if (message == null) {
        return;
      }
      if (!(message instanceof Map<?, ?> request)) {
        throw new IOException("work request is not a JSON object");
      }
      final List<String> lines = new ArrayList<>();
      final Object arguments = request.get("arguments");
      if (arguments instanceof List<?>) {
        for (final Object argument : (List<?>) arguments) {
          lines.add(String.valueOf(argument));
        }
      }
      // JSON omits a zero requestId, as singleplex requests always have.
      final Object requestId = request.get("requestId");
      final long responseId = requestId instanceof Number number ? number.longValue() : 0;
      final ByteArrayOutputStream captured = new ByteArrayOutputStream();
      final PrintStream capture =
          new PrintStream(captured, /* autoFlush= */ true, StandardCharsets.UTF_8);
      int exit = 0;
      System.setOut(capture);
      System.setErr(capture);
      try {
        handle(lines, check);
      } catch (IOException | RuntimeException err) {
        capture.println(name + ": " + err);
        exit = 1;
      } finally {
        System.setOut(stdout);
        System.setErr(stderr);
      }
      capture.flush();
      final String response =
          "{\"exitCode\":"
              + exit
              + ",\"output\":"
              + Json.quote(captured.toString(StandardCharsets.UTF_8))
              + ",\"requestId\":"
              + responseId
              + "}\n";
      out.write(response.getBytes(StandardCharsets.UTF_8));
      out.flush();
    }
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
