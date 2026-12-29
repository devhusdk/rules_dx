package dx.java.maven;

import java.io.IOException;
import java.io.UncheckedIOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Objects;
import java.util.regex.Pattern;
import java.util.stream.Stream;
import org.apache.maven.model.Model;
import org.apache.maven.model.Resource;

/** Adds the build settings that change what Maven makes and that the import does not apply. */
final class Unapplied {
  /** A value that resource filtering replaces. */
  private static final Pattern PLACEHOLDER =
      Pattern.compile("\\$\\{[^}\\s]+\\}|@[A-Za-z][\\w.-]*@");

  /** The pom files of the repository. */
  private final PomFiles files;

  /** Where the settings are written. */
  private final Project project;

  Unapplied(final PomFiles files, final Project project) {
    this.files = files;
    this.project = project;
  }

  void add(final Path pom, final Model model) {
    if (model.getBuild() != null) {
      Stream.concat(
              model.getBuild().getResources().stream(),
              model.getBuild().getTestResources().stream())
          .filter(Resource::isFiltering)
          .map(Resource::getDirectory)
          .filter(Objects::nonNull)
          .forEach(directory -> filtered(pom.resolveSibling(directory).normalize()));
    }
  }

  private void filtered(final Path directory) {
    if (!Files.isDirectory(directory)) {
      return;
    }
    try (Stream<Path> paths = Files.walk(directory)) {
      paths
          .filter(Files::isRegularFile)
          .filter(Unapplied::holdsPlaceholder)
          .sorted()
          .forEach(path -> project.add("filtered", files.file(path)));
    } catch (IOException error) {
      throw new UncheckedIOException(error);
    }
  }

  private static boolean holdsPlaceholder(final Path path) {
    try {
      return PLACEHOLDER
          .matcher(new String(Files.readAllBytes(path), StandardCharsets.ISO_8859_1))
          .find();
    } catch (IOException error) {
      throw new UncheckedIOException(error);
    }
  }
}
