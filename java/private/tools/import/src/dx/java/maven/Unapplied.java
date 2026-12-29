package dx.java.maven;

import java.io.IOException;
import java.io.UncheckedIOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Objects;
import java.util.regex.Pattern;
import java.util.stream.Stream;
import org.apache.maven.model.Model;
import org.apache.maven.model.Resource;
import org.codehaus.plexus.util.xml.Xpp3Dom;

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
    compilerOptions(model);
    testOptions(model);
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

  private void compilerOptions(final Model model) {
    if (Objects.equals(model.getProperties().getProperty("maven.compiler.parameters"), "true")) {
      option("-parameters");
    }
    Processors.compiler(model).forEach(this::configured);
  }

  private void configured(final Xpp3Dom configuration) {
    if (flag(configuration, "parameters")) {
      option("-parameters");
    }
    if (flag(configuration, "enablePreview")) {
      option("--enable-preview");
    }
    final Xpp3Dom single = configuration.getChild("compilerArgument");
    if (single != null) {
      option(single.getValue());
    }
    final Xpp3Dom listed = configuration.getChild("compilerArgs");
    if (listed != null) {
      Stream.of(listed.getChildren()).map(Xpp3Dom::getValue).forEach(this::option);
    }
  }

  private void option(final String value) {
    if (value != null && !value.isBlank()) {
      project.add("options", value.trim());
    }
  }

  private static boolean flag(final Xpp3Dom configuration, final String name) {
    final Xpp3Dom child = configuration.getChild(name);
    return child != null && Objects.equals(child.getValue(), "true");
  }

  private void testOptions(final Model model) {
    if (model.getBuild() == null) {
      return;
    }
    model.getBuild().getPlugins().stream()
        .filter(
            plugin ->
                List.of("maven-surefire-plugin", "maven-failsafe-plugin")
                    .contains(plugin.getArtifactId()))
        .flatMap(Processors::configurations)
        .forEach(this::tested);
  }

  private void tested(final Xpp3Dom configuration) {
    final Xpp3Dom line = configuration.getChild("argLine");
    if (line != null && line.getValue() != null) {
      project.add("test_options", "argLine " + line.getValue().trim());
    }
    Stream.of("systemPropertyVariables", "environmentVariables")
        .map(configuration::getChild)
        .filter(Objects::nonNull)
        .forEach(
            map ->
                Stream.of(map.getChildren())
                    .forEach(
                        entry ->
                            project.add("test_options", map.getName() + " " + entry.getName())));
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
