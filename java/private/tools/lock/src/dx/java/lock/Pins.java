package dx.java.lock;

import java.io.IOException;
import java.io.OutputStream;
import java.io.UncheckedIOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.NavigableMap;
import java.util.TreeMap;
import org.apache.maven.artifact.versioning.ComparableVersion;
import org.apache.maven.model.Dependency;
import org.apache.maven.model.DependencyManagement;
import org.apache.maven.model.Model;
import org.apache.maven.model.io.xpp3.MavenXpp3Writer;
import org.eclipse.aether.artifact.Artifact;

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

  boolean raise(final Artifact asked) {
    final String library = asked.getGroupId() + ":" + asked.getArtifactId();
    final Dependency file = new Dependency();
    file.setGroupId(asked.getGroupId());
    file.setArtifactId(asked.getArtifactId());
    file.setType(asked.getExtension());
    file.setClassifier(asked.getClassifier());
    final boolean added = files.putIfAbsent(file.getManagementKey(), file) == null;
    final ComparableVersion version = new ComparableVersion(asked.getVersion());
    final ComparableVersion before = versions.get(library);
    final boolean higher = before == null || version.compareTo(before) > 0;
    if (higher) {
      versions.put(library, version);
    }
    return added || higher;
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
              final String library = file.getGroupId() + ":" + file.getArtifactId();
              file.setVersion(versions.get(library).toString());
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
