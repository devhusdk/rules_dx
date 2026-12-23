package dx.quality.host;

import dx.quality.worker.Request;
import dx.quality.worker.Worker;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.FileDescriptor;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CompletableFuture;
import java.util.stream.Collectors;
import java.util.stream.Stream;

/** Tests {@link ToolHost} and {@link HostedTool} with the fixture tool's jar. */
public final class ToolHostTest {
  /** The argument of a tool's second run. */
  private static final String SECOND = "second";

  /** The first argument of the host process. */
  private static final String HOST_MODE = "--persistent_worker";

  private ToolHostTest() {}

  private record Ran(int code, String stdout, String stderr) {}

  /** Runs the test, or the host in a process the test starts. */
  public static void main(final String[] args) throws IOException, InterruptedException {
    if (args[0].equals(HOST_MODE)) {
      System.exit(Worker.runJob("jvm_host", List.of(args), ToolHost::run));
    }
    try {
      test(args);
    } finally {
      System.setErr(
          new PrintStream(
              new FileOutputStream(FileDescriptor.err),
              /* autoFlush= */ true,
              StandardCharsets.UTF_8));
    }
  }

  private static void test(final String... args) throws IOException, InterruptedException {
    final String jar = Path.of(System.getenv("TEST_SRCDIR"), args[0]).toString();
    final Ran ran =
        run(HostedTool.of("dx.quality.host.FixtureTool.exit", List.of(jar)), "3", "a b");
    expect(ran.code() == 3, "an int entry's result is the exit code", String.valueOf(ran.code()));
    expect(ran.stdout().equals("3 a b"), "stdout is captured", ran.stdout());
    expect(ran.stderr().equals("err"), "stderr is captured", ran.stderr());

    final Ran exited = run(HostedTool.of("dx.quality.host.FixtureTool.main", List.of(jar)), "4");
    expect(exited.code() == 4, "System.exit ends the tool only", String.valueOf(exited.code()));
    expect(
        exited.stdout().equals("9223372036854775807") && exited.stderr().isEmpty(),
        "an exit keeps what the tool printed before it",
        exited.stdout() + exited.stderr());

    final Ran thrown = run(HostedTool.of("dx.quality.host.FixtureTool.fail", List.of(jar)), "boom");
    expect(thrown.code() == 1, "a throw is exit 1", String.valueOf(thrown.code()));
    expect(
        thrown
            .stderr()
            .startsWith("Exception in thread \"main\" java.lang.IllegalStateException: boom"),
        "a throw prints its trace as a fresh JVM would",
        thrown.stderr());

    final HostedTool kept = HostedTool.of("dx.quality.host.FixtureTool.kept", List.of(jar));
    run(kept, "first");
    final Ran later = run(kept, SECOND);
    expect(
        later.stderr().equals(SECOND),
        "a stream kept from an earlier run writes to the current run",
        later.stderr());

    final HostedTool closing = HostedTool.of("dx.quality.host.FixtureTool.closing", List.of(jar));
    run(closing, "first");
    final Ran reopened = run(closing, SECOND);
    expect(
        reopened.stdout().equals(SECOND),
        "a run that closes standard output leaves it open for the next",
        reopened.stdout());

    final Path source = Files.writeString(Files.createTempFile("source", ".kt"), "a");
    final HostedTool unclosed = HostedTool.of("dx.quality.host.FixtureTool.unclosed", List.of(jar));
    for (final String how :
        List.of("by name", "by file", "by a class that extends the stream", "by name")) {
      final Ran reread = run(unclosed, how, source.toString());
      expect(
          reread.stdout().equals("falsea"),
          "a file a run leaves open is closed at its end, and " + how + " is one read",
          reread.toString());
    }
    final HostedTool closed = HostedTool.of("dx.quality.host.FixtureTool.closed", List.of(jar));
    final Ran closedOnce = run(closed, source.toString());
    expect(
        closedOnce.stdout().equals("false"),
        "a class that extends the stream is closed once, and its file with it",
        closedOnce.toString());
    Files.delete(source);

    final HostedTool archives = HostedTool.of("dx.quality.host.FixtureTool.archives", List.of(jar));
    run(archives, jar);
    final Ran again = run(archives, jar);
    expect(
        again.stdout().equals("[] 3"),
        "an archive or a class loader a run leaves open is closed at its end",
        again.toString());

    final HostedTool leaky = HostedTool.of("dx.quality.host.FixtureTool.leaky", List.of(jar));
    final Ran once = run(leaky, "set");
    final Ran twice = run(leaky, "set");
    expect(
        twice.stdout().equals("unset"),
        "a property a run sets is gone for the next",
        twice.stdout());
    expect(
        once.stderr().contains("warned") && twice.stderr().contains("warned"),
        "every run starts from the default logging setup",
        twice.stderr());

    final Map<Path, HostedTool> tools =
        ToolHost.tools(
            Request.parse(
                List.of(
                    "binary=bin/tool",
                    "entry=dx.quality.host.FixtureTool.exit",
                    "classpath=" + jar,
                    "binary=bin/located",
                    "entry=dx.quality.host.FixtureTool.located",
                    "classpath=" + jar),
                "binary",
                "entry",
                "classpath"));
    final String binary = Path.of("bin/tool").toAbsolutePath().toString();
    final String located = Path.of("bin/located").toAbsolutePath().toString();
    final String directory = System.getProperty("user.dir");
    final String calls =
        call("elsewhere", binary, "0", "\u00e9")
            + call("elsewhere", "other", "x")
            + call("else/where", located);
    final ByteArrayOutputStream answers = new ByteArrayOutputStream();
    ToolHost.serve(
        new ByteArrayInputStream(calls.getBytes(StandardCharsets.UTF_8)),
        answers,
        tools,
        new CompletableFuture<>());
    final String expected = "ran 0 4 3\n0 \u00e9err" + "spawn\n" + "ran 0 10 0\nelse/where";
    final String answered = answers.toString(StandardCharsets.UTF_8);
    expect(
        answered.equals(expected),
        "a hosted call runs in its directory and is answered with its output, any other handed"
            + " back",
        answered);
    expect(
        directory.equals(System.getProperty("user.dir")),
        "the host's own directory is back after a call",
        System.getProperty("user.dir"));

    final List<String> flags = List.of(args).subList(1, args.length);
    final Ran hung = host(flags, jar, "hang");
    expect(
        hung.code() == 1 && hung.stdout().isEmpty(),
        "a host whose tool outlives its caller stops without an answer",
        hung.toString());
    expect(hung.stderr().contains("called hang"), "it passes on the caller's log", hung.stderr());
    final Ran exhausted = host(flags, jar, "exhausted");
    expect(
        exhausted.code() != 0 && exhausted.stdout().isEmpty(),
        "a host that ran out of memory stops without an answer",
        exhausted.toString());
    expect(exhausted.stderr().contains("OutOfMemoryError"), "it says why", exhausted.stderr());
  }

  /** Runs a host with one request, whose caller calls the fixture's {@code entry}. */
  private static Ran host(final List<String> flags, final String jar, final String entry)
      throws IOException, InterruptedException {
    final String java = ProcessHandle.current().info().command().orElseThrow();
    final String request =
        Stream.of(
                "exec=" + java,
                "arg=-cp",
                "arg=" + jar,
                "arg=dx.quality.host.FixtureCaller",
                "arg=" + entry,
                "binary=" + entry,
                "entry=dx.quality.host.FixtureTool." + entry,
                "classpath=" + jar)
            .map(ToolHostTest::quoted)
            .collect(Collectors.joining(",", "{\"arguments\":[", "]}\n"));
    final List<String> command = new ArrayList<>(List.of(java));
    command.addAll(flags);
    command.addAll(
        List.of(
            "-cp", System.getProperty("java.class.path"), ToolHostTest.class.getName(), HOST_MODE));
    final Path log = Files.createTempFile("tool_host_test", ".log");
    final Process host = new ProcessBuilder(command).redirectError(log.toFile()).start();
    try (OutputStream requests = host.getOutputStream()) {
      requests.write(request.getBytes(StandardCharsets.UTF_8));
    }
    try (InputStream answers = host.getInputStream()) {
      final String answered = new String(answers.readAllBytes(), StandardCharsets.UTF_8);
      return new Ran(host.waitFor(), answered, Files.readString(log));
    }
  }

  private static Ran run(final HostedTool tool, final String... args) throws IOException {
    final ByteArrayOutputStream stdout = new ByteArrayOutputStream();
    final ByteArrayOutputStream stderr = new ByteArrayOutputStream();
    final int code = tool.run(List.of(args), "", stdout, stderr);
    return new Ran(
        code, stdout.toString(StandardCharsets.UTF_8), stderr.toString(StandardCharsets.UTF_8));
  }

  /** A call that asks the host to run {@code argv} in {@code directory}. */
  private static String call(final String directory, final String... argv) {
    return Stream.of(argv)
        .map(ToolHostTest::quoted)
        .collect(Collectors.joining(",", "{\"argv\":[", "],\"cwd\":" + quoted(directory) + "}\n"));
  }

  private static String quoted(final String text) {
    return "\"" + text.replace("\\", "\\\\") + "\"";
  }

  private static void expect(final boolean condition, final String what, final String detail) {
    if (!condition) {
      throw new AssertionError(what + ": " + detail);
    }
  }
}
