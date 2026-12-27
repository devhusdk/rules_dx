package dx.quality.scalac;

import dx.quality.worker.Diagnostics;
import java.io.File;
import java.io.IOException;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.LocalDateTime;
import java.util.ArrayList;
import java.util.List;
import java.util.stream.Stream;
import java.util.zip.ZipEntry;
import java.util.zip.ZipOutputStream;

/** Compiles one source with the main class of a Scala compiler into a jar. */
public final class ScalaJar {
  /** The number of arguments before the compiler jars. */
  private static final int FIXED_ARGS = 3;

  /** The time of every entry, so that equal sources give equal jars. */
  private static final LocalDateTime ENTRY_TIME = LocalDateTime.of(1980, 1, 1, 0, 0);

  private ScalaJar() {}

  /** Runs the program on the compiler's main class, the jar to write, the source and the jars. */
  public static void main(final String[] args) throws IOException, ReflectiveOperationException {
    final List<String> jars = List.of(args).subList(FIXED_ARGS, args.length);
    final Path classes = Files.createTempDirectory("scala_jar");
    try {
      compile(args[0], jars, classes, args[2]);
      pack(classes, Path.of(args[1]));
    } finally {
      Diagnostics.delete(classes);
    }
  }

  private static void compile(
      final String compiler, final List<String> jars, final Path classes, final String source)
      throws IOException, ReflectiveOperationException {
    final List<URL> urls = new ArrayList<>();
    for (final String jar : jars) {
      urls.add(Path.of(jar).toUri().toURL());
    }
    final String[] options = {
      "-classpath", String.join(File.pathSeparator, jars), "-d", classes.toString(), source,
    };
    try (URLClassLoader loader =
        URLClassLoader.newInstance(
            urls.toArray(new URL[0]), ClassLoader.getPlatformClassLoader())) {
      loader
          .loadClass(compiler)
          .getMethod("process", String[].class)
          .invoke(null, (Object) options);
    }
  }

  private static ZipEntry entry(final Path name) {
    final ZipEntry entry = new ZipEntry(name.toString().replace(File.separatorChar, '/'));
    entry.setTimeLocal(ENTRY_TIME);
    return entry;
  }

  private static void pack(final Path classes, final Path jar) throws IOException {
    final List<Path> files;
    try (Stream<Path> walk = Files.walk(classes)) {
      files = walk.filter(Files::isRegularFile).sorted().toList();
    }
    if (files.isEmpty()) {
      throw new IOException("the compiler wrote no class for " + jar);
    }
    try (ZipOutputStream zip = new ZipOutputStream(Files.newOutputStream(jar))) {
      for (final Path file : files) {
        zip.putNextEntry(entry(classes.relativize(file)));
        Files.copy(file, zip);
        zip.closeEntry();
      }
    }
  }
}
