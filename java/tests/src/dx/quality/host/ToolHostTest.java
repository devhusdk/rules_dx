package dx.quality.host;

import dx.quality.worker.Request;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;

/** Tests {@link ToolHost} and {@link HostedTool} with the fixture tool's jar. */
public final class ToolHostTest {
  /** The argument of a tool's second run. */
  private static final String SECOND = "second";

  private ToolHostTest() {}

  private record Ran(int code, String stdout, String stderr) {}

  /** Runs the program. */
  public static void main(final String[] args) throws IOException {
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
                    "classpath=" + jar),
                "binary",
                "entry",
                "classpath"));
    final String binary = Path.of("bin/tool").toAbsolutePath().toString();
    final String calls =
        "{\"argv\":[" + quoted(binary) + ",\"0\",\"\u00e9\"]}\n{\"argv\":[\"other\",\"x\"]}\n";
    final ByteArrayOutputStream answers = new ByteArrayOutputStream();
    ToolHost.serve(
        new ByteArrayInputStream(calls.getBytes(StandardCharsets.UTF_8)), answers, tools);
    final String expected = "ran 0 4 3\n0 \u00e9err" + "spawn\n";
    final String answered = answers.toString(StandardCharsets.UTF_8);
    expect(
        answered.equals(expected),
        "a hosted call is answered with its output and any other is handed back",
        answered);
  }

  private static Ran run(final HostedTool tool, final String... args) throws IOException {
    final ByteArrayOutputStream stdout = new ByteArrayOutputStream();
    final ByteArrayOutputStream stderr = new ByteArrayOutputStream();
    final int code = tool.run(List.of(args), stdout, stderr);
    return new Ran(
        code, stdout.toString(StandardCharsets.UTF_8), stderr.toString(StandardCharsets.UTF_8));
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
