package dx.quality.host;

import dx.quality.worker.JsonText;
import dx.quality.worker.Request;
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
import java.util.concurrent.ExecutionException;
import java.util.concurrent.FutureTask;
import java.util.stream.Collectors;

/**
 * Runs {@code quality_exec} and answers its tool calls: a hosted tool runs in this JVM, any other
 * tool is handed back for {@code quality_exec} to spawn.
 */
public final class ToolHost {
  private ToolHost() {}

  /**
   * Runs one request of {@code exec=}, {@code arg=} and, per hosted tool, {@code binary=}, {@code
   * entry=} and {@code classpath=} lines.
   */
  public static void run(final List<String> lines) throws IOException {
    final Request request = Request.parse(lines, "exec", "arg", "binary", "entry", "classpath");
    final String exec = request.last("exec");
    if (exec == null) {
      throw new IOException("request has no exec= line");
    }
    final List<String> command = new ArrayList<>();
    command.add(Path.of(exec).toAbsolutePath().toString());
    command.addAll(request.all("arg"));
    final Process child = new ProcessBuilder(command).start();
    final FutureTask<byte[]> log = new FutureTask<>(child.getErrorStream()::readAllBytes);
    final Thread drain = new Thread(log, "quality_exec stderr");
    drain.setDaemon(true);
    drain.start();
    IOException served = null;
    try (InputStream calls = child.getInputStream();
        OutputStream answers = child.getOutputStream()) {
      serve(calls, answers, tools(request));
    } catch (IOException err) {
      served = err;
    }
    final int code = exited(child);
    final byte[] stderr = collected(log);
    if (code != 0) {
      throw new IOException(
          exec + " exited with " + code + ":\n" + new String(stderr, StandardCharsets.UTF_8));
    }
    if (served != null) {
      throw served;
    }
  }

  /** Answers the tool calls read from {@code calls} on {@code answers} until {@code calls} ends. */
  public static void serve(
      final InputStream calls, final OutputStream answers, final Map<Path, HostedTool> tools)
      throws IOException {
    final Reader reader = new BufferedReader(new InputStreamReader(calls, StandardCharsets.UTF_8));
    for (Object message = JsonText.read(reader); message != null; message = JsonText.read(reader)) {
      final List<String> argv = argv(message);
      final HostedTool tool = argv.isEmpty() ? null : tools.get(key(argv.get(0)));
      if (tool == null) {
        answers.write("spawn\n".getBytes(StandardCharsets.UTF_8));
      } else {
        answer(tool, argv.subList(1, argv.size()), answers);
      }
      answers.flush();
    }
  }

  private static void answer(
      final HostedTool tool, final List<String> args, final OutputStream answers)
      throws IOException {
    final ByteArrayOutputStream stdout = new ByteArrayOutputStream();
    final ByteArrayOutputStream stderr = new ByteArrayOutputStream();
    final int code = tool.run(args, stdout, stderr);
    answers.write(
        ("ran " + code + " " + stdout.size() + " " + stderr.size() + "\n")
            .getBytes(StandardCharsets.UTF_8));
    stdout.writeTo(answers);
    stderr.writeTo(answers);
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

  private static int exited(final Process child) throws IOException {
    try {
      return child.waitFor();
    } catch (InterruptedException err) {
      Thread.currentThread().interrupt();
      child.destroyForcibly();
      throw new IOException("interrupted waiting for quality_exec", err);
    }
  }

  private static byte[] collected(final FutureTask<byte[]> log) throws IOException {
    try {
      return log.get();
    } catch (ExecutionException err) {
      throw new IOException("reading quality_exec stderr", err);
    } catch (InterruptedException err) {
      Thread.currentThread().interrupt();
      throw new IOException("interrupted reading quality_exec stderr", err);
    }
  }
}
