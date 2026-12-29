package dx.java.maven;

import java.nio.file.Path;
import java.util.List;
import java.util.NavigableMap;
import java.util.Objects;
import java.util.TreeMap;
import java.util.stream.Stream;
import org.apache.maven.model.Dependency;
import org.apache.maven.model.InputLocation;
import org.apache.maven.model.Model;
import org.apache.maven.model.Plugin;
import org.apache.maven.model.PluginExecution;
import org.codehaus.plexus.util.xml.Xpp3Dom;

/** Adds the libraries that a project uses. */
final class Dependencies {
  /** The scope of a library that is a jar on disk. */
  private static final String ON_DISK = "system";

  /** The pom files of the repository. */
  private final PomFiles files;

  /** Where the libraries are written. */
  private final Project project;

  Dependencies(final PomFiles files, final Project project) {
    this.files = files;
    this.project = project;
  }

  void add(final Path pom, final Model model) {
    project.module(Names.of(model));
    model.getDependencies().forEach(this::dependency);
    PomReader.managed(model).stream()
        .filter(
            managed ->
                managed.getVersion() != null && pom.equals(files.source(managed.getLocation(""))))
        .filter(managed -> !files.builds(Names.of(managed)))
        .forEach(managed -> project.add("managed", Names.of(managed) + ":" + managed.getVersion()));
    if (model.getBuild() != null) {
      final NavigableMap<String, String> versions = new TreeMap<>();
      PomReader.managed(model).stream()
          .filter(managed -> managed.getVersion() != null)
          .forEach(managed -> versions.put(Names.of(managed), managed.getVersion()));
      model.getBuild().getPlugins().stream()
          .filter(plugin -> Objects.equals(plugin.getArtifactId(), "maven-compiler-plugin"))
          .flatMap(Dependencies::processors)
          .forEach(path -> processor(path, versions));
    }
  }

  private void dependency(final Dependency dependency) {
    final String name = Names.of(dependency);
    final boolean runs = runs(dependency.getScope());
    if (files.builds(name)) {
      if (runs) {
        project.add("runtime_projects", name);
      }
      project.add("test_projects", name);
    } else if (Objects.equals(dependency.getScope(), ON_DISK)) {
      project.add(ON_DISK, library(dependency));
    } else {
      project.add("libraries", library(dependency).classpaths(runs));
    }
  }

  private static boolean runs(final String scope) {
    return scope == null || scope.equals("compile") || scope.equals("runtime");
  }

  static Library named(final Dependency dependency) {
    final List<String> exclusions =
        dependency.getExclusions().stream()
            .map(exclusion -> exclusion.getGroupId() + ":" + exclusion.getArtifactId())
            .distinct()
            .toList();
    return new Library(dependency.getGroupId(), dependency.getArtifactId(), dependency.getVersion())
        .packaging(dependency.getType())
        .exclusions(exclusions)
        .classifier(dependency.getClassifier());
  }

  private Library library(final Dependency dependency) {
    final Library library = named(dependency);
    final InputLocation location = dependency.getLocation("");
    final Path pom = files.source(location);
    if (pom != null) {
      library.place(files.file(pom), location.getLineNumber());
    }
    return library;
  }

  private static Stream<Xpp3Dom> processors(final Plugin plugin) {
    return Stream.concat(
            Stream.of(plugin.getConfiguration()),
            plugin.getExecutions().stream().map(PluginExecution::getConfiguration))
        .filter(Xpp3Dom.class::isInstance)
        .map(configuration -> ((Xpp3Dom) configuration).getChild("annotationProcessorPaths"))
        .filter(Objects::nonNull)
        .flatMap(paths -> Stream.of(paths.getChildren()));
  }

  private void processor(final Xpp3Dom path, final NavigableMap<String, String> versions) {
    final String group = text(path, "groupId");
    final String artifact = text(path, "artifactId");
    final String name = group + ":" + artifact;
    if (!files.builds(name)) {
      final String version = text(path, "version");
      final Library library =
          new Library(group, artifact, version == null ? versions.get(name) : version);
      project.add("libraries", library.classifier(text(path, "classifier")));
      project.add("processors", name);
      project.add("test_processors", name);
    }
  }

  private static String text(final Xpp3Dom element, final String child) {
    final Xpp3Dom found = element.getChild(child);
    return found == null ? null : found.getValue();
  }
}
