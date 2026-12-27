package dx.bench;

import java.io.File;
import java.io.IOException;
import java.io.OutputStream;
import java.io.UncheckedIOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.Enumeration;
import java.util.List;
import java.util.Objects;
import java.util.stream.Stream;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;
import java.util.zip.ZipOutputStream;

/** Runs the JMH bytecode generator over a compiled library. */
public final class JmhGenerate {
  /** The time of every entry, so that equal inputs give equal jars. */
  private static final long EPOCH = 315532800000L;

  /** The number of arguments before the classpath jars. */
  private static final int FIXED_ARGS = 3;

  private JmhGenerate() {}

  /** Generates the JMH sources and resources for the library. */
  public static void main(final String[] args) throws IOException, InterruptedException {
    if (args.length < FIXED_ARGS) {
      throw new IllegalArgumentException(
          "usage: JmhGenerate lib.jar out.srcjar out.resources.jar classpath-jar...");
    }
    final Path work = Files.createTempDirectory("jmh-generate");
    final Path classes = work.resolve("classes");
    final Path sources = work.resolve("sources");
    final Path resources = work.resolve("resources");
    Files.createDirectories(classes);
    Files.createDirectories(sources);
    Files.createDirectories(resources);
    unzip(Paths.get(args[0]), classes);

    generate(
        work, List.of(args).subList(FIXED_ARGS, args.length), List.of(classes, sources, resources));

    zip(sources, Paths.get(args[1]));
    zip(resources, Paths.get(args[2]));
  }

  private static void generate(
      final Path work, final List<String> jars, final List<Path> directories)
      throws IOException, InterruptedException {
    final List<String> classpath = new ArrayList<>();
    classpath.add(System.getProperty("java.class.path"));
    for (final String jar : jars) {
      classpath.add(Paths.get(jar).toAbsolutePath().toString());
    }
    final String joined = String.join(File.pathSeparator, classpath).replace('\\', '/');
    final Path argfile =
        Files.writeString(work.resolve("classpath.args"), "-cp \"" + joined + "\"\n");
    final List<String> command = new ArrayList<>();
    command.add(Paths.get(System.getProperty("java.home"), "bin", "java").toString());
    command.add("@" + argfile);
    command.add("org.openjdk.jmh.generators.bytecode.JmhBytecodeGenerator");
    for (final Path directory : directories) {
      command.add(directory.toString());
    }
    command.add("reflection");
    final int status = new ProcessBuilder(command).inheritIO().start().waitFor();
    if (status != 0) {
      throw new IOException("the JMH generator failed with exit status " + status);
    }
  }

  private static void unzip(final Path jar, final Path dir) throws IOException {
    try (ZipFile zip = new ZipFile(jar.toFile())) {
      final Enumeration<? extends ZipEntry> entries = zip.entries();
      while (entries.hasMoreElements()) {
        final ZipEntry entry = entries.nextElement();
        final Path target = dir.resolve(entry.getName()).normalize();
        if (!target.startsWith(dir)) {
          throw new IOException("entry escapes the output directory: " + entry.getName());
        }
        if (entry.isDirectory()) {
          Files.createDirectories(target);
        } else {
          Files.createDirectories(Objects.requireNonNull(target.getParent()));
          Files.copy(zip.getInputStream(entry), target);
        }
      }
    }
  }

  private static ZipEntry entry(final Path name) {
    final ZipEntry entry = new ZipEntry(name.toString().replace('\\', '/'));
    entry.setTime(EPOCH);
    return entry;
  }

  private static void zip(final Path dir, final Path out) throws IOException {
    final List<Path> files;
    try (Stream<Path> walk = Files.walk(dir)) {
      files = walk.filter(Files::isRegularFile).sorted().toList();
    }
    try (OutputStream raw = Files.newOutputStream(out);
        ZipOutputStream zip = new ZipOutputStream(raw)) {
      for (final Path file : files) {
        zip.putNextEntry(entry(dir.relativize(file)));
        try {
          Files.copy(file, zip);
        } catch (IOException e) {
          throw new UncheckedIOException(e);
        }
        zip.closeEntry();
      }
    }
  }
}
