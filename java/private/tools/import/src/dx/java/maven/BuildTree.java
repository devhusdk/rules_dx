package dx.java.maven;

import java.nio.file.Path;
import java.util.ArrayDeque;
import java.util.Deque;
import java.util.HashSet;
import java.util.Set;
import java.util.stream.Stream;
import org.apache.maven.model.Model;
import org.apache.maven.model.ModelBase;

/** The pom files that a build from the topmost ones reaches. */
final class BuildTree {
  /** The pom files of the repository. */
  private final PomFiles files;

  /** The pom files reached. */
  private final Set<Path> reached = new HashSet<>();

  BuildTree(final PomFiles files) {
    this.files = files;
    final Deque<Path> open = new ArrayDeque<>();
    files.paths().stream().filter(this::topmost).forEach(open::add);
    while (!open.isEmpty()) {
      final Path pom = open.remove();
      if (reached.add(pom)) {
        modules(pom).forEach(open::add);
      }
    }
  }

  boolean reaches(final Path pom) {
    return reached.contains(pom);
  }

  private boolean topmost(final Path pom) {
    final Path folder = folder(pom);
    return files.paths().stream()
        .map(BuildTree::folder)
        .noneMatch(other -> !other.equals(folder) && folder.startsWith(other));
  }

  private static Path folder(final Path pom) {
    return pom.resolve("..").normalize();
  }

  private Stream<Path> modules(final Path pom) {
    final Set<Path> known = files.paths();
    final Model model = files.model(pom);
    return Stream.concat(Stream.of((ModelBase) model), model.getProfiles().stream())
        .flatMap(base -> base.getModules().stream())
        .map(module -> pom.resolveSibling(module.trim()).normalize())
        .map(path -> known.contains(path) ? path : path.resolve("pom.xml"))
        .filter(known::contains);
  }
}
