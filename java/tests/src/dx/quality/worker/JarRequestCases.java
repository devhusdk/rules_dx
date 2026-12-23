package dx.quality.worker;

import static dx.quality.checktest.CheckTestSupport.expect;
import static dx.quality.checktest.CheckTestSupport.write;
import static dx.quality.worker.JarCopiesTest.FIRST;
import static dx.quality.worker.JarCopiesTest.JAR;
import static dx.quality.worker.JarCopiesTest.copied;
import static dx.quality.worker.JarCopiesTest.input;

import java.io.Closeable;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.concurrent.atomic.AtomicInteger;

/** The cases of {@link JarCopiesTest} for hosts, compiler options and compilers. */
final class JarRequestCases {
  /** The system property that names the operating system. */
  private static final String OS = "os.name";

  private JarRequestCases() {}

  static void onlyWindowsCopies(final Path dir) throws IOException {
    final String jar = write(dir, JAR, FIRST).toString();
    final String host = System.getProperty(OS);
    try {
      System.setProperty(OS, "Windows Server 2025");
      final String copy = copied(JarCopies.ofHost(), jar, FIRST);
      expect(!copy.equals(jar), "a worker on Windows opens a copy", copy);
      System.setProperty(OS, "Linux");
      final String opened = copied(JarCopies.ofHost(), jar, FIRST);
      expect(opened.equals(jar), "a worker elsewhere opens the jar itself", opened);
    } finally {
      System.setProperty(OS, host);
    }
  }

  static void compilerOptionsNameCopies(final Path dir) throws IOException {
    final JarCopies jars = JarCopies.in(dir);
    final String one = write(dir, JAR, FIRST).toString();
    final String two = write(dir, "in/b=1,2.jar", FIRST).toString();
    final List<Object> inputs = List.of(input(one, FIRST), input(two, FIRST));
    final String first = copied(jars, one, FIRST);
    final String second = copied(jars, two, FIRST);
    for (final String option :
        List.of(
            "scalacopt=-P:dependency-analyzer:indirect-jars:%s;%s",
            "scalacopt=-Xplugin:%s:%s",
            "kotlincopt=-Xfriend-paths=%s,%s",
            "direct=%s\t//a:%s",
            "scalacopt=-Xplugin:gone.jar:%s;%s.txt")) {
      final String opened = jars.request(List.of(option.formatted(one, two)), inputs).get(0);
      final String wanted = option.formatted(first, option.endsWith(".txt") ? two : second);
      expect(opened.equals(wanted), "an option names the copies", opened);
      expect(!opened.contains("\\") || wanted.contains(two), "a copy has slashes", opened);
    }
  }

  static void jarsWithoutDigestsAreCopied(final Path dir) throws IOException {
    final JarCopies jars = JarCopies.in(dir);
    final String mapped = write(dir, "bazel-out/cfg/bin/a.jar", FIRST).toString();
    final String unmapped = dir.resolve("bazel-out/k8-opt-exec/bin/a.jar").toString();
    final List<String> lines = List.of("classpath=" + mapped);
    final String copy = jars.request(lines, List.of(input(unmapped, FIRST))).get(0);
    expect(!copy.equals(lines.get(0)), "a jar at a mapped path is copied", copy);
    for (final List<Object> inputs : List.of(List.of(), List.<Object>of(input(mapped, "")))) {
      final String same = jars.request(lines, inputs).get(0);
      expect(same.equals(copy), "equal content without a digest uses the same copy", same);
    }
    write(dir, "bazel-out/cfg/bin/a.jar", "second");
    final String changed = jars.request(lines, List.of(input(unmapped, "2"))).get(0);
    final Path opened = Path.of(changed.substring(changed.indexOf('=') + 1));
    expect(
        !changed.equals(copy) && Files.readString(opened).equals("second"),
        "changed content without a digest gets its own copy",
        changed);
  }

  static void changedCompilersAreClosed(final Path dir) throws IOException {
    final JarCopies jars = JarCopies.in(dir);
    final String jar = write(dir, JAR, FIRST).toString();
    final String other = write(dir, "in/b.jar", FIRST).toString();
    final AtomicInteger closed = new AtomicInteger();
    final CompilerLoader.Factory factory = (urls, parent) -> new CountingLoader(closed);
    final List<String> compiler = List.of(copied(jars, jar, FIRST), copied(jars, other, FIRST));
    final ClassLoader kept = CompilerLoader.get(List.of(compiler.get(1)), factory);
    CompilerLoader.get(compiler, factory);
    copied(jars, jar, FIRST);
    expect(closed.get() == 0, "an unchanged compiler stays open", closed.toString());
    copied(jars, jar, "second");
    expect(closed.get() == 1, "a changed compiler is closed", closed.toString());
    expect(
        CompilerLoader.get(List.of(compiler.get(1)), factory).equals(kept),
        "another compiler stays open",
        closed.toString());
  }

  /** A loader that counts how often one is closed. */
  private static final class CountingLoader extends ClassLoader implements Closeable {
    /** The number of closed loaders. */
    private final AtomicInteger closed;

    private CountingLoader(final AtomicInteger closed) {
      super(getPlatformClassLoader());
      this.closed = closed;
    }

    @Override
    public void close() {
      closed.incrementAndGet();
    }
  }
}
