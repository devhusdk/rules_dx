package dx.java.maven;

import java.nio.file.Path;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import java.util.TreeSet;
import java.util.function.Consumer;
import org.apache.maven.model.Dependency;
import org.apache.maven.model.DependencyManagement;
import org.apache.maven.model.ModelBase;
import org.apache.maven.model.Parent;
import org.apache.maven.model.building.DefaultModelBuilder;
import org.apache.maven.model.building.DefaultModelBuilderFactory;
import org.apache.maven.model.building.DefaultModelBuildingRequest;
import org.apache.maven.model.building.ModelBuildingException;
import org.apache.maven.model.building.ModelBuildingRequest;
import org.apache.maven.model.building.ModelBuildingResult;
import org.apache.maven.model.building.ModelProblem;

/** Reads what each pom file declares once Maven has applied its parents and properties. */
final class PomReader {
  /** The pom files of the repository. */
  private final PomFiles files;

  /** Where the poms of other projects come from. */
  private final Repositories repositories;

  /** The files that the build of the repository reaches. */
  private final BuildTree tree;

  PomReader(final PomFiles files, final Repositories repositories) {
    this.files = files;
    this.repositories = repositories;
    this.tree = new BuildTree(files);
  }

  Project read(final Path pom) {
    final String file = files.file(pom);
    if (!tree.reaches(pom)) {
      return Project.unlisted(file);
    }
    final Project project = Project.listed(file);
    final Set<String> unfetched = new TreeSet<>();
    try {
      final DefaultModelBuilder builder = new DefaultModelBuilderFactory().newInstance();
      final ModelBuildingRequest request = request(pom, unfetched::add);
      final ModelBuildingResult first = builder.build(request);
      boms(project, first);
      final ModelBuildingResult last = builder.build(request, first);
      new Dependencies(files, project).add(pom, last.getEffectiveModel());
      new Leftovers(files, project).add(last);
      new CompilerSettings().read(last.getEffectiveModel(), project);
      new TestSettings().read(last.getEffectiveModel(), project);
      new Unapplied(files, project).add(pom, last.getEffectiveModel());
    } catch (ModelBuildingException error) {
      final String message =
          error.getProblems().stream()
              .filter(problem -> problem.getSeverity() != ModelProblem.Severity.WARNING)
              .map(ModelProblem::getMessage)
              .findFirst()
              .orElseGet(error::getMessage);
      final Project failed = Project.failed(file, message);
      unfetched.forEach(pomName -> failed.add("unfetched", pomName));
      return failed;
    }
    return project;
  }

  private ModelBuildingRequest request(final Path pom, final Consumer<String> unfetched) {
    return new DefaultModelBuildingRequest()
        .setPomFile(pom.toFile())
        .setValidationLevel(ModelBuildingRequest.VALIDATION_LEVEL_MINIMAL)
        .setProcessPlugins(false)
        .setTwoPhaseBuilding(true)
        .setLocationTracking(true)
        .setSystemProperties(System.getProperties())
        .setModelResolver(
            new PomResolver(
                files, repositories, Map.of("central", repositories.central()), unfetched));
  }

  static List<Dependency> managed(final ModelBase model) {
    final DependencyManagement management = model.getDependencyManagement();
    return management == null ? List.of() : management.getDependencies();
  }

  private void boms(final Project project, final ModelBuildingResult result) {
    managed(result.getEffectiveModel()).stream()
        .filter(PomReader::imported)
        .filter(managed -> !files.builds(Names.of(managed)))
        .filter(managed -> files.holds(managed.getLocation("")))
        .map(Dependencies::named)
        .forEach(library -> project.add("boms", library));
    final List<String> lineage = result.getModelIds();
    final int outside = firstOutside(result);
    final boolean manages =
        lineage.subList(outside, lineage.size()).stream()
            .filter(id -> !id.isEmpty())
            .anyMatch(id -> !managed(result.getRawModel(id)).isEmpty());
    if (manages) {
      final Parent parent = result.getRawModel(lineage.get(outside - 1)).getParent();
      project.add(
          "boms", new Library(parent.getGroupId(), parent.getArtifactId(), parent.getVersion()));
    }
  }

  private static boolean imported(final Dependency dependency) {
    return Objects.equals(dependency.getScope(), "import")
        && Objects.equals(dependency.getType(), "pom");
  }

  private int firstOutside(final ModelBuildingResult result) {
    final List<String> lineage = result.getModelIds();
    int index = 1;
    while (index < lineage.size()
        && !lineage.get(index).isEmpty()
        && files.builds(Names.of(result.getRawModel(lineage.get(index))))) {
      index++;
    }
    return index;
  }
}
