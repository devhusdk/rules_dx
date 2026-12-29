package dx.java.maven;

import java.util.List;
import java.util.NavigableMap;
import java.util.Objects;
import java.util.TreeMap;
import java.util.stream.Stream;
import org.apache.maven.model.Build;
import org.apache.maven.model.Dependency;
import org.apache.maven.model.Model;
import org.apache.maven.model.Plugin;
import org.apache.maven.model.PluginExecution;
import org.apache.maven.model.PluginManagement;
import org.codehaus.plexus.util.xml.Xpp3Dom;

/** Adds the annotation processors that the compiler of a project runs. */
final class Processors {
  /** The pom files of the repository. */
  private final PomFiles files;

  /** Where the processors are written. */
  private final Project project;

  Processors(final PomFiles files, final Project project) {
    this.files = files;
    this.project = project;
  }

  void add(final Model model) {
    final List<Xpp3Dom> configurations = compiler(model).toList();
    final List<Xpp3Dom> paths =
        configurations.stream()
            .map(configuration -> configuration.getChild("annotationProcessorPaths"))
            .filter(Objects::nonNull)
            .flatMap(listed -> Stream.of(listed.getChildren()))
            .toList();
    if (!paths.isEmpty()) {
      final NavigableMap<String, String> versions = new TreeMap<>();
      PomReader.managed(model).stream()
          .filter(managed -> managed.getVersion() != null)
          .forEach(managed -> versions.put(Names.of(managed), managed.getVersion()));
      paths.forEach(path -> listed(path, versions));
    } else if (!disabled(model, configurations)) {
      model.getDependencies().forEach(this::found);
    }
  }

  private void found(final Dependency dependency) {
    final String name = Names.of(dependency);
    final String scope = dependency.getScope();
    if (runsFromClasspath(name) && !Objects.equals(scope, "runtime")) {
      if (!Objects.equals(scope, "test")) {
        project.add("processors", name);
      }
      project.add("test_processors", name);
    }
  }

  private static boolean runsFromClasspath(final String name) {
    return switch (name) {
      case "org.hibernate:hibernate-jpamodelgen",
          "org.hibernate.orm:hibernate-jpamodelgen",
          "org.immutables:value",
          "org.mapstruct:mapstruct-processor",
          "org.projectlombok:lombok",
          "org.springframework.boot:spring-boot-configuration-processor" ->
          true;
      default -> false;
    };
  }

  private static boolean disabled(final Model model, final List<Xpp3Dom> configurations) {
    return Objects.equals(model.getProperties().getProperty("maven.compiler.proc"), "none")
        || configurations.stream()
            .anyMatch(configuration -> Objects.equals(text(configuration, "proc"), "none"));
  }

  static Stream<Xpp3Dom> compiler(final Model model) {
    return bound(model, "maven-compiler-plugin");
  }

  static Stream<Xpp3Dom> bound(final Model model, final String artifact) {
    final Build build = model.getBuild();
    if (build == null) {
      return Stream.empty();
    }
    final List<Plugin> declared = named(build.getPlugins(), artifact);
    final PluginManagement managed = build.getPluginManagement();
    final List<Plugin> used =
        declared.isEmpty() && managed != null ? named(managed.getPlugins(), artifact) : declared;
    return used.stream().flatMap(Processors::configurations);
  }

  private static List<Plugin> named(final List<Plugin> plugins, final String artifact) {
    return plugins.stream()
        .filter(plugin -> Objects.equals(plugin.getArtifactId(), artifact))
        .toList();
  }

  static Stream<Xpp3Dom> configurations(final Plugin plugin) {
    return Stream.concat(
            Stream.of(plugin.getConfiguration()),
            plugin.getExecutions().stream().map(PluginExecution::getConfiguration))
        .filter(Xpp3Dom.class::isInstance)
        .map(Xpp3Dom.class::cast);
  }

  private void listed(final Xpp3Dom path, final NavigableMap<String, String> versions) {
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
