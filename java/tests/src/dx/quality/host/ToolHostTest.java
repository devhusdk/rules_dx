package dx.quality.host;

import static dx.quality.checktest.CheckTestSupport.expect;
import static dx.quality.host.HostCalls.quoted;

import dx.quality.host.HostCalls.Ran;
import dx.quality.worker.JarCopies;
import dx.quality.worker.Request;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.FileDescriptor;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CompletableFuture;
import java.util.stream.Collectors;
import java.util.stream.Stream;

/** Tests {@link ToolHost} and {@link HostedTool} with the fixture tool's jar. */
public final class ToolHostTest {
  /** The argument of a tool's second run. */
  private static final String SECOND = "second";

  private ToolHostTest() {}

  /** Runs the test. */
  public static void main(final String[] args) throws IOException {
    try {
      test(Path.of(System.getenv("TEST_SRCDIR"), args[0]).toString());
    } finally {
      System.setErr(
          new PrintStream(
              new FileOutputStream(FileDescriptor.err),
              /* autoFlush= */ true,
              StandardCharsets.UTF_8));
    }
  }

  private static void test(final String jar) throws IOException {
    final Ran local =
        run(HostedTool.of("dx.quality.host.FixtureTool.localIsLoopback", List.of(jar)));
    expect(
        local.stdout().equals("true"),
        "the machine's own name is loopback, also when a tool is the first to ask",
        local.toString());
    testResults(jar);
    testStreams(jar);
    testFiles(jar);
    testProperties(jar);
    testServe(jar);
  }

  /** Tests the exit code and output of runs that return, exit and throw. */
  private static void testResults(final String jar) throws IOException {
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
  }

  /** Tests that a run gets its own streams, whatever an earlier run did with them. */
  private static void testStreams(final String jar) throws IOException {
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
  }

  /** Tests that the files a run leaves open are closed at its end. */
  private static void testFiles(final String jar) throws IOException {
    final Path source = Files.writeString(Files.createTempFile("source", ".kt"), "a");
    final HostedTool unclosed =
        HostedTool.of("dx.quality.host.FixtureFiles.unclosed", List.of(jar));
    for (final String how :
        List.of("by name", "by file", "by a class that extends the stream", "by name")) {
      final Ran reread = run(unclosed, how, source.toString());
      expect(
          reread.stdout().equals("falsea"),
          "a file a run leaves open is closed at its end, and " + how + " is one read",
          reread.toString());
    }
    final HostedTool closed = HostedTool.of("dx.quality.host.FixtureFiles.closed", List.of(jar));
    final Ran closedOnce = run(closed, source.toString());
    expect(
        closedOnce.stdout().equals("false"),
        "a class that extends the stream is closed once, and its file with it",
        closedOnce.toString());
    Files.delete(source);
  }

  /** Tests that a run leaves no property or logging setup to the next. */
  private static void testProperties(final String jar) throws IOException {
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
  }

  /** Tests the answers to the calls of a tool's caller. */
  private static void testServe(final String jar) throws IOException {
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
        JarCopies.none(),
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
        .map(HostCalls::quoted)
        .collect(Collectors.joining(",", "{\"argv\":[", "],\"cwd\":" + quoted(directory) + "}\n"));
  }
}
