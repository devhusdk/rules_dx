package dx.quality.worker;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.Closeable;
import java.io.IOException;
import java.io.StringReader;
import java.io.UncheckedIOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Objects;

/** Self-checking test for {@link Worker}; exits non-zero on the first failed expectation. */
public final class WorkerTest {
  /** The response field of the exit code. */
  private static final String EXIT_CODE = "exitCode";

  /** The system property that names the operating system. */
  private static final String OS = "os.name";

  /** The name of the tool under test. */
  private static final String NAME = "worker_test";

  private WorkerTest() {}

  /** Runs the program. */
  public static void main(final String[] args) throws IOException {
    final Path dir = Files.createTempDirectory("worker_test");
    closeFailureDropsTheCachedLoader(dir);
    runWithoutWorkerCopiesOnWindows(dir);
    final Path first = dir.resolve("first.json");
    final Path second = dir.resolve("second.json");
    final Path crashed = dir.resolve("crashed.json");
    final String requests =
        "{\n  \"arguments\": [\"output="
            + json(first)
            + "\", \"source=a \\\"b\\\"\\u00e9\"],\n  \"requestId\": 0\n}\n"
            + "{\"arguments\":[\"output="
            + json(second)
            + "\",\"fail\"],\"inputs\":[{\"path\":\"x\",\"digest\":\"YQ==\"}],\"requestId\":0}\n"
            + "{\"arguments\":[\"output="
            + json(crashed)
            + "\",\"crash\"],\"requestId\":2}\n"
            + "{\"arguments\":[\"output="
            + json(dir.resolve("last.json"))
            + "\"],\"requestId\":3}\n";
    final ByteArrayOutputStream out = new ByteArrayOutputStream();
    Worker.serve(
        NAME,
        new ByteArrayInputStream(requests.getBytes(StandardCharsets.UTF_8)),
        out,
        JarCopies.none(),
        WorkerTest::check);
    final List<String> responses = out.toString(StandardCharsets.UTF_8).lines().toList();
    expect(responses.size() == 4, "four responses", out.toString(StandardCharsets.UTF_8));

    final Map<?, ?> response = (Map<?, ?>) JsonText.read(new StringReader(responses.get(0)));
    expect(
        Long.valueOf(0).equals(response.get(EXIT_CODE)),
        "first request succeeds",
        responses.get(0));
    expect(
        ("printed" + System.lineSeparator()).equals(response.get("output")),
        "stdout goes to the response",
        responses.get(0));
    expect(
        Objects.equals(Files.readString(first), "source=a \"b\"\u00e9"),
        "log written to output=",
        Files.readString(first));

    final Map<?, ?> failed = (Map<?, ?>) JsonText.read(new StringReader(responses.get(1)));
    expect(
        Long.valueOf(1).equals(failed.get(EXIT_CODE)), "check failure is exit 1", responses.get(1));
    expect(
        String.valueOf(failed.get("output")).contains("worker_test: java.io.IOException: boom"),
        "failure is reported",
        responses.get(1));
    expect(!Files.exists(second), "no log on failure", second.toString());

    final Map<?, ?> crash = (Map<?, ?>) JsonText.read(new StringReader(responses.get(2)));
    expect(Long.valueOf(1).equals(crash.get(EXIT_CODE)), "a crash is exit 1", responses.get(2));
    expect(
        String.valueOf(crash.get("output"))
            .contains("java.io.UncheckedIOException: java.io.IOException: crash"),
        "the crash is reported",
        responses.get(2));
    final Map<?, ?> after = (Map<?, ?>) JsonText.read(new StringReader(responses.get(3)));
    expect(
        Long.valueOf(0).equals(after.get(EXIT_CODE)), "the worker keeps serving", responses.get(3));
    spentJobStopsTheWorker();
  }

  private static void runWithoutWorkerCopiesOnWindows(final Path dir) throws IOException {
    final Path jar = Files.write(dir.resolve("tool.jar"), new byte[] {1});
    final Path params = Files.writeString(dir.resolve("tool.params"), "");
    final List<String> opened = new ArrayList<>();
    final String host = System.getProperty(OS);
    try {
      for (final String name : List.of("Windows Server 2025", "Linux")) {
        System.setProperty(OS, name);
        final int exit =
            Worker.runJob(
                NAME,
                List.of("@" + params),
                (lines, jars) -> opened.add(jars.classpath(jar.toString(), dir)));
        expect(exit == 0, "a run without a worker succeeds on " + name, String.valueOf(exit));
      }
    } finally {
      System.setProperty(OS, host);
    }
    expect(!opened.get(0).equals(jar.toString()), "Windows opens a copy", opened.get(0));
    expect(opened.get(1).equals(jar.toString()), "Linux opens the jar itself", opened.get(1));
  }

  private static void spentJobStopsTheWorker() {
    final ByteArrayOutputStream out = new ByteArrayOutputStream();
    String stopped = "";
    try {
      Worker.serve(
          NAME,
          new ByteArrayInputStream(
              "{\"arguments\":[\"output=x\"]}\n".repeat(2).getBytes(StandardCharsets.UTF_8)),
          out,
          JarCopies.none(),
          request -> {
            throw new SpentException("spent");
          });
    } catch (IOException expected) {
      stopped = expected.getMessage();
    }
    expect(Objects.equals(stopped, "spent"), "a spent job stops the worker", stopped);
    expect(out.size() == 0, "a spent job gets no answer", out.toString(StandardCharsets.UTF_8));
  }

  private static String check(final List<String> request) throws IOException {
    if (request.contains("fail")) {
      throw new IOException("boom");
    }
    if (request.contains("crash")) {
      throw new UncheckedIOException(new IOException("crash"));
    }
    System.out.println("printed");
    return String.join("\n", request);
  }

  private static void closeFailureDropsTheCachedLoader(final Path dir) throws IOException {
    final Path one = Files.write(dir.resolve("one.jar"), new byte[] {1});
    final Path two = Files.write(dir.resolve("two.jar"), new byte[] {2, 2});
    final List<String> first = List.of(one.toString());
    final List<String> second = List.of(two.toString());
    final ClassLoader dead = CompilerLoader.get(first, (urls, parent) -> new FailingLoader());
    expect(dead instanceof FailingLoader, "the factory's loader is cached", "");
    CompilerLoader.get(second);
    expect(CompilerLoader.get(first).equals(dead), "another toolchain keeps it cached", "");
    Files.write(one, new byte[] {3, 3, 3});
    String closeError = "";
    try {
      CompilerLoader.get(first);
    } catch (IOException expected) {
      closeError = expected.getMessage();
    }
    expect(Objects.equals(closeError, "close failed"), "the close error surfaces", closeError);
    final ClassLoader fresh = CompilerLoader.get(first);
    expect(!fresh.equals(dead), "a loader whose close failed is not served again", "");
  }

  /** A loader whose close always fails. */
  private static final class FailingLoader extends ClassLoader implements Closeable {
    private FailingLoader() {
      super(getPlatformClassLoader());
    }

    @Override
    public void close() throws IOException {
      throw new IOException("close failed");
    }
  }

  private static String json(final Path path) {
    return path.toString().replace("\\", "\\\\");
  }

  private static void expect(final boolean condition, final String what, final String detail) {
    if (!condition) {
      throw new AssertionError(what + ": " + detail);
    }
  }
}
