package dx.docs.javadoc;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Optional;
import java.util.Set;
import java.util.TreeSet;

/** Reads the files that list the sources and the classpath of one extraction. */
final class ExtractInputs {
  private ExtractInputs() {}

  static Optional<List<Path>> readSources(final String manifest) throws IOException {
    final List<Path> sources = new ArrayList<>();
    for (final String line : Files.readAllLines(Paths.get(manifest), StandardCharsets.UTF_8)) {
      if (line.isEmpty()) {
        continue;
      }
      final Path source = Paths.get(line.split("\t", -1)[0]);
      if (!Files.isRegularFile(source)) {
        ExtractLog.ERR.println("javadoc_extract: missing source " + source);
        return Optional.empty();
      }
      sources.add(source);
    }
    if (sources.isEmpty()) {
      ExtractLog.ERR.println("javadoc_extract: the srcs manifest lists no sources");
      return Optional.empty();
    }
    return Optional.of(sources);
  }

  static Optional<Set<String>> readSortedClasspath(
      final String classpathFile, final String ownJarsFile) throws IOException {
    final Set<String> ownJars =
        new HashSet<>(Files.readAllLines(Paths.get(ownJarsFile), StandardCharsets.UTF_8));
    final Set<String> classpath = new TreeSet<>();
    for (final String line : Files.readAllLines(Paths.get(classpathFile), StandardCharsets.UTF_8)) {
      if (line.isEmpty() || ownJars.contains(line)) {
        continue;
      }
      if (!Files.exists(Paths.get(line))) {
        ExtractLog.ERR.println("javadoc_extract: missing classpath entry " + line);
        return Optional.empty();
      }
      classpath.add(line);
    }
    return Optional.of(classpath);
  }
}
