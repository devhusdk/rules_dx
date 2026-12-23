package dx.quality.worker;

import java.io.BufferedReader;
import java.io.ByteArrayOutputStream;
import java.io.FileDescriptor;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.io.PrintStream;
import java.io.Reader;
import java.net.URLConnection;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Optional;
import java.util.concurrent.Callable;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.FutureTask;

/** Entry point of the JVM check drivers and the JVM tool host. */
public final class Worker {
  /** Whether the JDK keeps each jar it reads through a {@code jar:} URL open. */
  private static final boolean KEEP_JARS = false;

  /** Whether the worker's print streams flush on every line. */
  private static final boolean AUTO_FLUSH = true;

  /** The process's own standard output, which the protocol answers on. */
  private static final PrintStream STDOUT =
      new PrintStream(new FileOutputStream(FileDescriptor.out), AUTO_FLUSH, StandardCharsets.UTF_8);

  /** The process's own standard error. */
  private static final PrintStream STDERR =
      new PrintStream(new FileOutputStream(FileDescriptor.err), AUTO_FLUSH, StandardCharsets.UTF_8);

  private Worker() {}

  /** One check run: the request lines without {@code output=}, returning the rendered log. */
  @FunctionalInterface
  public interface Check {
    /** Runs the check on {@code request} and returns the log to write. */
    String run(List<String> request) throws IOException;
  }

  /** One request run for its effects: the request lines, {@code output=} included. */
  @FunctionalInterface
  public interface Job {
    /**
     * Runs the request {@code lines}. A {@link SpentException} stops the worker without an answer,
     * so Bazel starts a fresh one for the next request.
     */
    void run(List<String> lines) throws IOException;
  }

  /** Runs one check tool and returns its process exit code. */
  public static int run(final String name, final List<String> args, final Check check) {
    return runJob(name, args, lines -> handle(lines, check));
  }

  /** Runs one request driver and returns its process exit code. */
  public static int runJob(final String name, final List<String> args, final Job job) {
    if (args.size() == 1 && Objects.equals(args.get(0), "--persistent_worker")) {
      return guarded(
          name + ": worker stopped: ",
          STDERR,
          () -> {
            serveJobs(name, System.in, STDOUT, job);
            return null;
          });
    }
    if (args.size() != 1 || !args.get(0).startsWith("@")) {
      STDERR.println(name + ": usage: " + name + " @params | --persistent_worker");
      return 1;
    }
    return guarded(
        name + ": ",
        STDERR,
        () -> {
          job.run(Files.readAllLines(Path.of(args.get(0).substring(1)), StandardCharsets.UTF_8));
          return null;
        });
  }

  /**
   * Answers work requests from {@code in} on {@code out} until {@code in} ends. The JDK keeps every
   * jar a jar URL was read from open unless its cache is off, and Windows deletes no open file, so
   * Bazel could not replace the inputs of the last request.
   */
  public static void serve(
      final String name, final InputStream input, final OutputStream out, final Check check)
      throws IOException {
    serveJobs(name, input, out, lines -> handle(lines, check));
  }

  private static void serveJobs(
      final String name, final InputStream input, final OutputStream out, final Job job)
      throws IOException {
    URLConnection.setDefaultUseCaches("jar", KEEP_JARS);
    final Reader reader = new BufferedReader(new InputStreamReader(input, StandardCharsets.UTF_8));
    final ByteArrayOutputStream captured = new ByteArrayOutputStream();
    final PrintStream capture = new PrintStream(captured, AUTO_FLUSH, StandardCharsets.UTF_8);
    System.setOut(capture);
    System.setErr(capture);
    try {
      for (Object message = JsonText.read(reader);
          message != null;
          message = JsonText.read(reader)) {
        if (!(message instanceof Map<?, ?> request)) {
          throw new IOException("work request is not a JSON object");
        }
        captured.reset();
        final int exit = answer(name, request, capture, job);
        capture.flush();
        final String response =
            "{\"exitCode\":"
                + exit
                + ",\"output\":"
                + JsonText.quote(captured.toString(StandardCharsets.UTF_8))
                + ",\"requestId\":"
                + requestId(request)
                + "}\n";
        out.write(response.getBytes(StandardCharsets.UTF_8));
        out.flush();
      }
    } finally {
      System.setOut(STDOUT);
      System.setErr(STDERR);
    }
  }

  private static int answer(
      final String name, final Map<?, ?> request, final PrintStream capture, final Job job)
      throws SpentException {
    final List<String> lines = new ArrayList<>();
    if (request.get("arguments") instanceof List<?> arguments) {
      for (final Object argument : arguments) {
        lines.add(String.valueOf(argument));
      }
    }
    final Optional<Throwable> failure =
        failure(
            () -> {
              job.run(lines);
              return null;
            });
    if (failure.isPresent() && failure.get() instanceof SpentException spent) {
      throw spent;
    }
    return logged(name + ": ", capture, failure);
  }

  private static int guarded(
      final String prefix, final PrintStream log, final Callable<Void> body) {
    return logged(prefix, log, failure(body));
  }

  private static int logged(
      final String prefix, final PrintStream log, final Optional<Throwable> failure) {
    failure.ifPresent(err -> log.println(prefix + err));
    return failure.isPresent() ? 1 : 0;
  }

  private static Optional<Throwable> failure(final Callable<Void> body) {
    final FutureTask<Void> task = new FutureTask<>(body);
    task.run();
    try {
      task.get();
      return Optional.empty();
    } catch (ExecutionException err) {
      return Optional.ofNullable(err.getCause());
    } catch (InterruptedException err) {
      Thread.currentThread().interrupt();
      return Optional.of(err);
    }
  }

  private static long requestId(final Map<?, ?> request) {
    return request.get("requestId") instanceof Number number ? number.longValue() : 0;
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
