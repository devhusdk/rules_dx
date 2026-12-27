package dx.java.maven;

import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.NavigableMap;
import java.util.Set;
import java.util.TreeMap;
import org.apache.maven.model.InputLocation;
import org.apache.maven.model.Model;
import org.apache.maven.model.io.xpp3.MavenXpp3Reader;
import org.codehaus.plexus.util.xml.pull.XmlPullParserException;

/** The pom files of one repository. */
final class PomFiles {
  /** The folder that file names start from. */
  private final Path root;

  /** Each pom file as written, by its path. */
  private final NavigableMap<Path, Model> models = new TreeMap<>();

  /** Each pom file by the group and artifact it builds. */
  private final NavigableMap<String, Path> names = new TreeMap<>();

  /** The files that are not a pom. */
  private final List<Project> unread = new ArrayList<>();

  private PomFiles(final Path root) {
    this.root = root;
  }

  static PomFiles read(final Path root, final List<String> files) {
    final PomFiles found = new PomFiles(root);
    files.forEach(found::add);
    return found;
  }

  private void add(final String file) {
    final Path pom = root.resolve(file).normalize();
    try (InputStream input = Files.newInputStream(pom)) {
      final Model model = new MavenXpp3Reader().read(input, false);
      models.put(pom, model);
      names.put(Names.of(model), pom);
    } catch (IOException | XmlPullParserException error) {
      unread.add(Project.failed(file, error.getMessage()));
    }
  }

  List<Project> broken() {
    return List.copyOf(unread);
  }

  Set<Path> paths() {
    return Collections.unmodifiableSet(models.keySet());
  }

  boolean builds(final String name) {
    return names.containsKey(name);
  }

  Path pom(final String name) {
    return names.get(name);
  }

  String file(final Path pom) {
    return root.relativize(pom).toString().replace(File.separatorChar, '/');
  }

  boolean holds(final InputLocation location) {
    return location == null || location.getSource() == null || source(location) != null;
  }

  Path source(final InputLocation location) {
    if (location == null || location.getSource() == null) {
      return null;
    }
    final String[] id = location.getSource().getModelId().split(":", -1);
    return names.get(id[0] + ":" + id[1]);
  }

  Model model(final Path pom) {
    return models.get(pom);
  }
}
