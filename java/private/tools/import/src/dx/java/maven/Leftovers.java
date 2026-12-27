package dx.java.maven;

import java.util.List;
import org.apache.maven.model.Model;
import org.apache.maven.model.Plugin;
import org.apache.maven.model.Profile;
import org.apache.maven.model.Repository;
import org.apache.maven.model.building.ModelBuildingResult;

/** Adds what a project declares and a catalog cannot hold. */
final class Leftovers {
  /** The pom files of the repository. */
  private final PomFiles files;

  /** Where the leftovers are written. */
  private final Project project;

  Leftovers(final PomFiles files, final Project project) {
    this.files = files;
    this.project = project;
  }

  void add(final ModelBuildingResult result) {
    final Model model = result.getRawModel();
    if (model.getBuild() != null) {
      model.getBuild().getPlugins().stream()
          .map(Plugin::getArtifactId)
          .forEach(plugin -> project.add("plugins", plugin));
    }
    model.getRepositories().stream()
        .map(Repository::getUrl)
        .filter(url -> !Repositories.isCentral(url))
        .forEach(url -> project.add("repositories", url));
    final List<String> active =
        result.getActivePomProfiles(result.getModelIds().get(0)).stream()
            .map(Profile::getId)
            .toList();
    model.getProfiles().stream()
        .filter(profile -> !active.contains(profile.getId()))
        .forEach(this::profile);
  }

  private void profile(final Profile profile) {
    profile.getDependencies().stream()
        .map(Names::of)
        .filter(name -> !files.builds(name))
        .forEach(name -> project.profile(profile.getId(), name));
  }
}
