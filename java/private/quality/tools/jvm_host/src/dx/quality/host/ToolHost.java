package dx.quality.host;

import dx.quality.worker.JarCopies;
import dx.quality.worker.JsonText;
import dx.quality.worker.Request;
import dx.quality.worker.SpentException;
import java.io.BufferedReader;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.io.Reader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Map;
import java.util.concurrent.Callable;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.FutureTask;
import java.util.stream.Collectors;

/** Runs {@code quality_exec} and answers its calls to hosted tools in this JVM. */
public final class ToolHost {
  /** The thread a fresh JVM runs a tool's entry on, which the tool's stack traces name. */
  private static final String TOOL_THREAD = "main";

  /** The option of scalafix whose jars it keeps open; no other hosted tool has it. */
  private static final String CLASSPATH = "--classpath";

  private ToolHost() {}

  /** Runs one request, which spends this JVM when quality_exec gives up on a tool. */
  public static void run(final List<String> lines, final JarCopies jars) throws IOException {
    final Request request = Request.parse(lines, "exec", "arg", "binary", "entry", "classpath");
    final String exec = request.last("exec");
    if (exec == null) {
      throw new IOException("request has no exec= line");
    }
    final List<String> command = new ArrayList<>();
    command.add(Path.of(exec).toAbsolutePath().toString());
    command.addAll(request.all("arg"));
    final Process child = new ProcessBuilder(command).start();
    final Running<byte[]> log =
        Running.start("quality_exec stderr", child.getErrorStream()::readAllBytes);
    IOException served = null;
    try (InputStream calls = child.getInputStream();
        OutputStream answers = child.getOutputStream()) {
      serve(calls, answers, tools(request), jars, log.ended());
    } catch (IOException err) {
      served = err;
    }
    final int code = exited(child);
    final String stderr = new String(log.result(), StandardCharsets.UTF_8);
    final String exit = exec + " exited with " + code + ":\n" + stderr;
    if (served != null) {
      throw failure(served, exit);
    }
    if (code != 0) {
      throw new IOException(exit);
    }
  }

  private static IOException failure(final IOException served, final String exit) {
    final String message = exit + served.getMessage();
    return served instanceof SpentException
        ? new SpentException(message)
        : new IOException(message, served);
  }

  /**
   * Answers the tool calls read from {@code calls} on {@code answers} until {@code calls} ends. A
   * tool still running when {@code caller} completes has nobody left to answer.
   */
  public static void serve(
      final InputStream calls,
      final OutputStream answers,
      final Map<Path, HostedTool> tools,
      final JarCopies jars,
      final CompletableFuture<?> caller)
      throws IOException {
    final Reader reader = new BufferedReader(new InputStreamReader(calls, StandardCharsets.UTF_8));
    for (Object message = JsonText.read(reader); message != null; message = JsonText.read(reader)) {
      final List<String> argv = argv(message);
      final HostedTool tool = argv.isEmpty() ? null : tools.get(key(argv.get(0)));
      if (tool == null) {
        answers.write("spawn\n".getBytes(StandardCharsets.UTF_8));
      } else {
        final String directory = directory(message);
        final List<String> args = opened(argv.subList(1, argv.size()), directory, jars);
        answer(tool, args, directory, answers, jars, caller);
      }
      answers.flush();
    }
  }

  /**
   * The arguments with the jars a tool keeps open, those of its class path, as {@code jars} has
   * them.
   */
  private static List<String> opened(
      final List<String> args, final String directory, final JarCopies jars) throws IOException {
    final List<String> opened = new ArrayList<>(args);
    final int value = args.indexOf(CLASSPATH) + 1;
    if (value > 0 && value < args.size()) {
      opened.set(value, jars.classpath(args.get(value), Path.of(directory)));
    }
    return opened;
  }

  private static void answer(
      final HostedTool tool,
      final List<String> args,
      final String directory,
      final OutputStream answers,
      final JarCopies jars,
      final CompletableFuture<?> caller)
      throws IOException {
    final ByteArrayOutputStream stdout = new ByteArrayOutputStream();
    final ByteArrayOutputStream stderr = new ByteArrayOutputStream();
    final Running<Integer> run =
        Running.start(TOOL_THREAD, () -> tool.run(args, directory, stdout, stderr));
    CompletableFuture.anyOf(run.ended(), caller).join();
    if (!run.ended().isDone()) {
      throw new SpentException("quality_exec ended before the tool it called");
    }
    final int code = run.result();
    final byte[] printed = jars.restored(stdout.toByteArray());
    final byte[] logged = jars.restored(stderr.toByteArray());
    answers.write(
        ("ran " + code + " " + printed.length + " " + logged.length + "\n")
            .getBytes(StandardCharsets.UTF_8));
    answers.write(printed);
    answers.write(logged);
  }

  /** The hosted tools of {@code request}, by the absolute path of each tool's binary. */
  public static Map<Path, HostedTool> tools(final Request request) throws IOException {
    final List<String> binaries = request.all("binary");
    final List<String> entries = request.all("entry");
    final List<String> classpaths = request.all("classpath");
    if (entries.size() != binaries.size() || classpaths.size() != binaries.size()) {
      throw new IOException("every binary= needs one entry= and one classpath=");
    }
    final List<Map.Entry<Path, HostedTool>> tools = new ArrayList<>();
    for (int i = 0; i < binaries.size(); i++) {
      final String classpath = classpaths.get(i);
      tools.add(
          Map.entry(
              key(binaries.get(i)),
              HostedTool.of(
                  entries.get(i),
                  classpath.isEmpty() ? List.of() : Arrays.asList(classpath.split("\t", -1)))));
    }
    return tools.stream()
        .collect(Collectors.toUnmodifiableMap(Map.Entry::getKey, Map.Entry::getValue));
  }

  private static Path key(final String path) {
    return Path.of(path).toAbsolutePath().normalize();
  }

  private static List<String> argv(final Object message) throws IOException {
    if (!(message instanceof Map<?, ?> call) || !(call.get("argv") instanceof List<?> argv)) {
      throw new IOException("tool call has no argv: " + message);
    }
    final List<String> args = new ArrayList<>();
    for (final Object arg : argv) {
      args.add(String.valueOf(arg));
    }
    return args;
  }

  private static String directory(final Object message) throws IOException {
    if (!(message instanceof Map<?, ?> call) || !(call.get("cwd") instanceof String directory)) {
      throw new IOException("tool call has no cwd: " + message);
    }
    return directory;
  }

  private static int exited(final Process child) throws IOException {
    try {
      return child.waitFor();
    } catch (InterruptedException err) {
      Thread.currentThread().interrupt();
      child.destroyForcibly();
      throw new IOException("interrupted waiting for quality_exec", err);
    }
  }

  /** A task on a thread of its own, and the signal that it has ended. */
  private record Running<T>(FutureTask<T> task, CompletableFuture<Void> ended) {
    private static <T> Running<T> start(final String name, final Callable<T> body) {
      final Running<T> running = new Running<>(new FutureTask<>(body), new CompletableFuture<>());
      final Thread thread =
          new Thread(
              () -> {
                running.task.run();
                running.ended.complete(null);
              },
              name);
      thread.setDaemon(true);
      thread.start();
      return running;
    }

    private T result() throws IOException {
      try {
        return task.get();
      } catch (ExecutionException err) {
        throw new IOException(String.valueOf(err.getCause()), err);
      } catch (InterruptedException err) {
        Thread.currentThread().interrupt();
        throw new IOException("interrupted", err);
      }
    }
  }
}
