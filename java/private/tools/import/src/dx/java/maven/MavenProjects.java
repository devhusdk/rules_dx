package dx.java.maven;

import java.io.FileDescriptor;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.OutputStream;
import java.nio.file.Path;
import java.util.Collection;
import java.util.List;
import java.util.stream.Stream;
import org.apache.maven.artifact.versioning.ComparableVersion;
import org.apache.maven.settings.building.SettingsBuildingException;

/** Prints the dependencies that a set of Maven projects declares, as Maven itself reads them. */
public final class MavenProjects {
  private MavenProjects() {}

  /** Prints one JSON object for the pom files under a root. */
  public static void main(final String[] args) throws IOException, SettingsBuildingException {
    final PomFiles files =
        PomFiles.read(Path.of(args[0]).toRealPath(), List.of(args).subList(1, args.length));
    final PomReader reader = new PomReader(files, Repositories.fromSettings());
    final List<Project> projects =
        Stream.concat(files.broken().stream(), files.paths().stream().map(reader::read)).toList();
    try (OutputStream stream = new FileOutputStream(FileDescriptor.out)) {
      Report.write(stream, projects, versions(projects));
    }
  }

  private static List<String> versions(final Collection<Project> projects) {
    return projects.stream()
        .flatMap(project -> project.versions().stream())
        .distinct()
        .map(ComparableVersion::new)
        .sorted()
        .map(ComparableVersion::toString)
        .toList();
  }
}
