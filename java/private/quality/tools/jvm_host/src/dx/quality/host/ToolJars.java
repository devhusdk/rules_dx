package dx.quality.host;

import dx.quality.worker.Request;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.URLClassLoader;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.LocalDateTime;
import java.util.Arrays;
import java.util.List;
import java.util.Map;
import java.util.jar.JarFile;
import java.util.regex.Pattern;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;
import java.util.zip.ZipOutputStream;

/**
 * Writes a tool's jars for the host, with every call of {@link System#exit} bound to {@link
 * ExitCall#throwExit} and every file, jar and class loader it opens closed when its run ends.
 */
public final class ToolJars {
  /** The signature files of a jar, which no longer match once a class of it changes. */
  private static final Pattern SIGNATURE =
      Pattern.compile("META-INF/[^/]+\\.(SF|RSA|DSA|EC)", Pattern.CASE_INSENSITIVE);

  /**
   * The time of every entry written, so that equal jars give equal bytes. For 1980-01-01 00:00 the
   * JDK would also store a time that depends on the host's time zone.
   */
  private static final LocalDateTime WRITTEN = LocalDateTime.of(2010, 1, 1, 0, 0);

  private ToolJars() {}

  /** Writes the jar of each {@code output=} line from the {@code input=} line at its place. */
  public static void write(final List<String> lines) throws IOException {
    final Request request = Request.parse(lines, "input", "output");
    final List<String> inputs = request.all("input");
    final List<String> outputs = request.all("output");
    if (inputs.size() != outputs.size()) {
      throw new IOException("every input= needs one output=");
    }
    for (int i = 0; i < inputs.size(); i++) {
      write(Path.of(inputs.get(i)), Path.of(outputs.get(i)));
    }
  }

  private static void write(final Path input, final Path output) throws IOException {
    try (ZipFile jar = new ZipFile(input.toFile())) {
      final List<? extends ZipEntry> entries = jar.stream().toList();
      if (changes(jar, entries)) {
        rebind(jar, entries, output);
      } else {
        Files.copy(input, output);
      }
    }
  }

  private static boolean changes(final ZipFile jar, final List<? extends ZipEntry> entries)
      throws IOException {
    for (final ZipEntry entry : entries) {
      if (isClass(entry)) {
        final byte[] bytes = read(jar, entry);
        if (!Arrays.equals(bytes, rebound(bytes))) {
          return true;
        }
      }
    }
    return false;
  }

  private static void rebind(
      final ZipFile jar, final List<? extends ZipEntry> entries, final Path output)
      throws IOException {
    try (ZipOutputStream out = new ZipOutputStream(Files.newOutputStream(output))) {
      for (final ZipEntry entry : entries) {
        if (!SIGNATURE.matcher(entry.getName()).matches()) {
          final byte[] bytes = read(jar, entry);
          put(out, entry.getName(), isClass(entry) ? rebound(bytes) : bytes);
        }
      }
    }
  }

  private static void put(final ZipOutputStream out, final String name, final byte[] bytes)
      throws IOException {
    final ZipEntry entry = new ZipEntry(name);
    entry.setTimeLocal(WRITTEN);
    out.putNextEntry(entry);
    out.write(bytes);
    out.closeEntry();
  }

  private static boolean isClass(final ZipEntry entry) {
    return entry.getName().endsWith(".class");
  }

  private static byte[] read(final ZipFile jar, final ZipEntry entry) throws IOException {
    try (InputStream in = jar.getInputStream(entry)) {
      return in.readAllBytes();
    }
  }

  private static byte[] rebound(final byte[] bytes) throws IOException {
    return ClassFile.rebound(
        closing(bytes), "java/lang/System", "exit", "(I)V", internal(ExitCall.class), "throwExit");
  }

  /** The class file {@code bytes}, with what it opens closed when the run ends. */
  static byte[] closing(final byte[] bytes) throws IOException {
    byte[] moved = bytes;
    final Map<Class<?>, Class<?>> closing =
        Map.of(
            FileInputStream.class, ToolFile.class,
            JarFile.class, ToolJar.class,
            URLClassLoader.class, ToolLoader.class,
            ZipFile.class, ToolZip.class);
    for (final Map.Entry<Class<?>, Class<?>> closed : closing.entrySet()) {
      moved = Creations.moved(moved, internal(closed.getKey()), internal(closed.getValue()));
    }
    return moved;
  }

  /** The name of {@code type} as class files spell it. */
  private static String internal(final Class<?> type) {
    return type.getName().replace('.', '/');
  }
}
