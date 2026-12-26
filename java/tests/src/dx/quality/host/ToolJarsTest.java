package dx.quality.host;

import java.io.ByteArrayOutputStream;
import java.io.FileDescriptor;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.TimeZone;
import java.util.concurrent.TimeUnit;
import java.util.jar.JarFile;
import java.util.stream.Collectors;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;
import java.util.zip.ZipOutputStream;
import javax.tools.ToolProvider;

/** Tests {@link ToolJars} with jars it writes itself. */
public final class ToolJarsTest {
  private ToolJarsTest() {}

  /** Runs the test. */
  public static void main(final String... args) throws IOException {
    try {
      test();
    } finally {
      System.setErr(
          new PrintStream(
              new FileOutputStream(FileDescriptor.err),
              /* autoFlush= */ true,
              StandardCharsets.UTF_8));
    }
  }

  private static void test() throws IOException {
    final String exiting = "Exiting.class";
    final Entry directory = new Entry("META-INF/", "");
    final Entry manifest =
        new Entry(JarFile.MANIFEST_NAME, "Manifest-Version: 1.0\r\nMulti-Release: true\r\n\r\n");
    final Entry signature = new Entry("META-INF/SIGNER.SF", "text");
    final Entry block = new Entry("META-INF/signer.rsa", "text");
    final Entry service = new Entry("META-INF/services/dx.Service", "text");
    final Entry plain = new Entry(exiting, classFile("class Exiting {}"));
    final Entry versioned =
        new Entry(
            "META-INF/versions/9/" + exiting,
            classFile("class Exiting { static void main(String... args) { System.exit(5); } }"));

    final Path signed = jar(List.of(directory, manifest, signature, block, service, plain), 1);
    final Path unchanged = Files.createTempDirectory("jars").resolve("unchanged.jar");
    ToolJars.write(List.of("input=" + signed, "output=" + unchanged));
    expect(
        Files.mismatch(signed, unchanged) == -1,
        "a jar that never exits stays as it is, signature included",
        names(unchanged));

    final List<Entry> entries =
        List.of(directory, manifest, signature, block, service, plain, versioned);
    final Path first = written(entries, 1, "UTC");
    for (final String zone :
        List.of("Etc/GMT+12", "America/New_York", "Europe/Copenhagen", "Pacific/Kiritimati")) {
      expect(
          Files.mismatch(first, written(entries, 2, zone)) == -1,
          "equal entries give equal jars in every time zone",
          zone);
    }
    final List<Entry> written = read(first);
    expect(
        written.size() == 5
            && written.subList(0, 4).equals(List.of(directory, manifest, service, plain))
            && written.get(4).name().equals(versioned.name()),
        "a changed jar loses its signature only",
        names(first));
    final ByteArrayOutputStream output = new ByteArrayOutputStream();
    final int code =
        HostedTool.of("Exiting.main", List.of(first.toString())).run(List.of(), "", output, output);
    expect(
        code == 5,
        "the class for this Java version exits the tool only",
        code + output.toString(StandardCharsets.UTF_8));
  }

  /** Writes a tool's jar on a host in the time zone {@code zone}. */
  private static Path written(final List<Entry> entries, final long time, final String zone)
      throws IOException {
    final Path input = jar(entries, time);
    final Path output = Files.createTempDirectory("jars").resolve("tool.jar");
    final TimeZone host = TimeZone.getDefault();
    TimeZone.setDefault(TimeZone.getTimeZone(zone));
    try {
      ToolJars.write(List.of("input=" + input, "output=" + output));
    } finally {
      TimeZone.setDefault(host);
    }
    return output;
  }

  /**
   * Compiles the class {@code Exiting} here, because coverage instruments the classes of this test.
   */
  private static String classFile(final String source) throws IOException {
    final Path directory = Files.createTempDirectory("classes");
    final Path file = Files.writeString(directory.resolve("Exiting.java"), source);
    final int code =
        ToolProvider.getSystemJavaCompiler()
            .run(null, null, null, "-d", directory.toString(), file.toString());
    expect(code == 0, "the tool compiles", source);
    return Files.readString(directory.resolve("Exiting.class"), StandardCharsets.ISO_8859_1);
  }

  private static Path jar(final List<Entry> entries, final long time) throws IOException {
    final Path path = Files.createTempFile("tool", ".jar");
    try (ZipOutputStream out = new ZipOutputStream(Files.newOutputStream(path))) {
      for (final Entry entry : entries) {
        out.putNextEntry(entry.at(time));
        out.write(entry.text().getBytes(StandardCharsets.ISO_8859_1));
        out.closeEntry();
      }
    }
    return path;
  }

  private static List<Entry> read(final Path jar) throws IOException {
    final List<Entry> entries = new ArrayList<>();
    try (ZipFile file = new ZipFile(jar.toFile())) {
      for (final ZipEntry entry : file.stream().toList()) {
        try (InputStream in = file.getInputStream(entry)) {
          entries.add(Entry.of(entry.getName(), in.readAllBytes()));
        }
      }
    }
    return entries;
  }

  private static String names(final Path jar) throws IOException {
    return read(jar).stream().map(Entry::name).collect(Collectors.joining(" "));
  }

  /** An entry of a jar, whose {@code text} holds one character for each byte. */
  private record Entry(String name, String text) {
    static Entry of(final String name, final byte[] bytes) {
      return new Entry(name, new String(bytes, StandardCharsets.ISO_8859_1));
    }

    ZipEntry at(final long time) {
      final ZipEntry entry = new ZipEntry(name);
      entry.setTime(TimeUnit.DAYS.toMillis(365 * 20) * time);
      return entry;
    }
  }

  private static void expect(final boolean condition, final String what, final String detail) {
    if (!condition) {
      throw new AssertionError(what + ": " + detail);
    }
  }
}
