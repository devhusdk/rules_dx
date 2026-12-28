package dx.quality.javac;

import static dx.quality.checktest.CheckTestSupport.EXIT_FAILED;
import static dx.quality.checktest.CheckTestSupport.EXIT_OK;
import static dx.quality.checktest.CheckTestSupport.SOURCE;
import static dx.quality.checktest.CheckTestSupport.expect;
import static dx.quality.checktest.CheckTestSupport.write;
import static dx.quality.checktest.CompilerChecks.runfile;

import dx.quality.checktest.CheckTestSupport;
import java.io.IOException;
import java.lang.management.ManagementFactory;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

/** Tests that a {@link JavacCheck} worker loads Error Prone once for all its requests. */
public final class JavacReuseTest {
  private JavacReuseTest() {}

  /** Runs the program. */
  public static void main(final String[] args) throws IOException {
    final Path dir = Files.createTempDirectory("javac_reuse_test");
    final long first = loadedBy(dir, "First");
    final long second = loadedBy(dir, "Second");
    expect(second < first / 10, "a later check reuses the loaded classes", first + ", " + second);
    crash(dir);
    CheckTestSupport.ok();
  }

  private static void crash(final Path dir) throws IOException {
    final String source =
        "package p;\nfinal class Deep { int sum(int a) { return a"
            + " + a".repeat(200_000)
            + "; } }\n";
    final String log = JavacCheck.check(List.of(SOURCE + write(dir, "p/Deep.java", source)));
    expect(log.contains(EXIT_FAILED), "a javac crash fails", log);
    expect(log.contains("java.lang.StackOverflowError"), "the crash is in the log", log);
  }

  private static long loadedBy(final Path dir, final String name) throws IOException {
    final String source = "package p;\nfinal class " + name + " {}\n";
    final List<String> request =
        List.of(
            SOURCE + write(dir, "p/" + name + ".java", source),
            "errorpronepath=" + runfile("ERROR_PRONE_JAR"),
            "errorpronepath=" + runfile("ERROR_PRONE_DATAFLOW_JAR"),
            "errorprone=" + runfile("ERROR_PRONE_CONFIG"));
    final long before = ManagementFactory.getClassLoadingMXBean().getTotalLoadedClassCount();
    final String log = JavacCheck.check(request);
    expect(log.contains(EXIT_OK), "the check passes", log);
    return ManagementFactory.getClassLoadingMXBean().getTotalLoadedClassCount() - before;
  }
}
