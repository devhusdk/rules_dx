package dx.java.lock;

import com.github.bazelbuild.rules_jvm_external.Coordinates;
import java.io.IOException;
import java.io.OutputStream;
import java.io.UncheckedIOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.NavigableMap;
import java.util.Objects;
import java.util.Optional;
import java.util.TreeMap;
import org.apache.maven.artifact.versioning.ComparableVersion;
import org.apache.maven.artifact.versioning.InvalidVersionSpecificationException;
import org.apache.maven.artifact.versioning.Restriction;
import org.apache.maven.artifact.versioning.VersionRange;
import org.apache.maven.model.Dependency;
import org.apache.maven.model.DependencyManagement;
import org.apache.maven.model.Model;
import org.apache.maven.model.io.xpp3.MavenXpp3Writer;

/** The versions that a resolver has to take, as a BOM in its local repository. */
final class Pins {
  /** The local repository. */
  private final Path repository;

  /** The highest version of each library. */
  private final NavigableMap<String, ComparableVersion> versions = new TreeMap<>();

  /** The files of the libraries. */
  private final NavigableMap<String, Dependency> files = new TreeMap<>();

  Pins(final Path repository) {
    this.repository = repository;
  }

  static Dependency dependency(final Coordinates library) {
    return dependency(
        library.getGroupId(),
        library.getArtifactId(),
        library.getExtension(),
        library.getClassifier(),
        library.getVersion());
  }

  static Dependency dependency(
      final String group,
      final String artifact,
      final String type,
      final String classifier,
      final String version) {
    final Dependency file = new Dependency();
    file.setGroupId(group);
    file.setArtifactId(artifact);
    file.setType(Objects.requireNonNullElse(type, "jar"));
    file.setClassifier(classifier);
    file.setVersion(version);
    return file;
  }

  static String name(final Dependency library) {
    return library.getGroupId() + ":" + library.getArtifactId();
  }

  /** Returns the version that a library is asked for in, and nothing for a range of versions. */
  static Optional<ComparableVersion> version(final Dependency asked) {
    try {
      final VersionRange range = VersionRange.createFromVersionSpec(asked.getVersion());
      return Optional.ofNullable(range.getRecommendedVersion())
          .or(
              () ->
                  range.getRestrictions().stream()
                      .filter(only -> only.getLowerBound() != null)
                      .filter(only -> only.getLowerBound().equals(only.getUpperBound()))
                      .map(Restriction::getLowerBound)
                      .findFirst())
          .map(version -> new ComparableVersion(version.toString()));
    } catch (InvalidVersionSpecificationException error) {
      return Optional.empty();
    }
  }

  /** Returns whether a library got a higher version than before. */
  boolean raise(final List<Dependency> asked) {
    return asked.stream().map(this::raise).reduce(false, Boolean::logicalOr);
  }

  private boolean raise(final Dependency asked) {
    final Optional<ComparableVersion> version = version(asked);
    if (version.isEmpty()) {
      return false;
    }
    final ComparableVersion before = versions.get(name(asked));
    final boolean higher = before == null || version.get().compareTo(before) > 0;
    if (higher) {
      versions.put(name(asked), version.get());
    }
    final Dependency file =
        dependency(
            asked.getGroupId(),
            asked.getArtifactId(),
            asked.getType(),
            asked.getClassifier(),
            null);
    return files.putIfAbsent(file.getManagementKey(), file) == null || higher;
  }

  String write() {
    final Model bom = new Model();
    bom.setModelVersion("4.0.0");
    bom.setGroupId("dx");
    bom.setArtifactId("pins");
    bom.setVersion("1");
    bom.setPackaging("pom");
    bom.setDependencyManagement(new DependencyManagement());
    files
        .values()
        .forEach(
            file -> {
              file.setVersion(versions.get(name(file)).toString());
              bom.getDependencyManagement().addDependency(file);
            });
    try {
      final Path directory = Files.createDirectories(repository.resolve("dx/pins/1"));
      try (OutputStream stream = Files.newOutputStream(directory.resolve("pins-1.pom"))) {
        new MavenXpp3Writer().write(stream, bom);
      }
    } catch (IOException error) {
      throw new UncheckedIOException(error);
    }
    return bom.getGroupId() + ":" + bom.getArtifactId() + ":" + bom.getVersion();
  }
}
