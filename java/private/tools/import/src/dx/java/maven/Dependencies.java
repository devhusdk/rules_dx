package dx.java.maven;

import java.nio.file.Path;
import java.util.List;
import java.util.Objects;
import org.apache.maven.model.Dependency;
import org.apache.maven.model.InputLocation;
import org.apache.maven.model.Model;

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
    new Processors(files, project).add(model);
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
}
