package dx.quality.host;

import static dx.quality.checktest.CheckTestSupport.expect;

import dx.quality.host.HostCalls.Ran;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.stream.Collectors;

/** Tests {@link HostMain} in its own process, as a worker and with a params file. */
public final class HostProcessTest {
  private HostProcessTest() {}

  /** Runs the test. */
  public static void main(final String[] args) throws IOException, InterruptedException {
    test(
        List.of(args).subList(1, args.length),
        Path.of(System.getenv("TEST_SRCDIR"), args[0]).toString());
  }

  private static void test(final List<String> flags, final String jar)
      throws IOException, InterruptedException {
    final Ran served = worker(flags, jar, "located");
    expect(
        served.code() == 0
            && served.stdout().equals("{\"exitCode\":0,\"output\":\"\",\"requestId\":0}\n"),
        "a worker started with the names of its tools answers a request",
        served.toString());
    final Path params = Files.createTempFile("host_process_test", ".params");
    Files.write(params, request(jar, "located"));
    final Ran single = host(flags, "@" + params, "");
    expect(
        single.code() == 0 && single.stdout().isEmpty(),
        "a host started with the names of its tools runs the request of a params file",
        single.toString());
    final Ran hung = worker(flags, jar, "hang");
    expect(
        hung.code() == 1 && hung.stdout().isEmpty(),
        "a host whose tool outlives its caller stops without an answer",
        hung.toString());
    expect(hung.stderr().contains("called hang"), "it passes on the caller's log", hung.stderr());
    final Ran exhausted = worker(flags, jar, "exhausted");
    expect(
        exhausted.code() != 0 && exhausted.stdout().isEmpty(),
        "a host that ran out of memory stops without an answer",
        exhausted.toString());
    expect(exhausted.stderr().contains("OutOfMemoryError"), "it says why", exhausted.stderr());
  }

  private static String java() {
    return ProcessHandle.current().info().command().orElseThrow();
  }

  /** The lines of a request whose caller calls the fixture's {@code entry}. */
  private static List<String> request(final String jar, final String entry) {
    return List.of(
        "exec=" + java(),
        "arg=-cp",
        "arg=" + jar,
        "arg=dx.quality.host.FixtureCaller",
        "arg=" + entry,
        "binary=" + entry,
        "entry=dx.quality.host.FixtureTool." + entry,
        "classpath=" + jar);
  }

  /** Runs a host as a worker that gets one {@link #request}. */
  private static Ran worker(final List<String> flags, final String jar, final String entry)
      throws IOException, InterruptedException {
    final String input =
        request(jar, entry).stream()
            .map(HostCalls::quoted)
            .collect(Collectors.joining(",", "{\"arguments\":[", "]}\n"));
    return host(flags, "--persistent_worker", input);
  }

  /** Runs a host whose last argument is {@code last} on the standard input {@code input}. */
  private static Ran host(final List<String> flags, final String last, final String input)
      throws IOException, InterruptedException {
    final List<String> command = new ArrayList<>(List.of(java()));
    command.addAll(flags);
    command.addAll(
        List.of(
            "-cp",
            System.getProperty("java.class.path"),
            HostMain.class.getName(),
            "--tools=bin/tool",
            last));
    final Path log = Files.createTempFile("host_process_test", ".log");
    final Process host = new ProcessBuilder(command).redirectError(log.toFile()).start();
    try (OutputStream requests = host.getOutputStream()) {
      requests.write(input.getBytes(StandardCharsets.UTF_8));
    }
    try (InputStream answers = host.getInputStream()) {
      final String answered = new String(answers.readAllBytes(), StandardCharsets.UTF_8);
      return new Ran(host.waitFor(), answered, Files.readString(log));
    }
  }
}
