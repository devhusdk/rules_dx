package dx.java.lock;

import com.github.bazelbuild.rules_jvm_external.Coordinates;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import org.apache.maven.model.Dependency;
import org.apache.maven.model.Parent;
import org.apache.maven.model.Repository;
import org.apache.maven.model.building.DefaultModelBuilder;
import org.apache.maven.model.building.DefaultModelBuilderFactory;
import org.apache.maven.model.building.DefaultModelBuildingRequest;
import org.apache.maven.model.building.FileModelSource;
import org.apache.maven.model.building.ModelBuildingException;
import org.apache.maven.model.building.ModelBuildingRequest;
import org.apache.maven.model.resolution.ModelResolver;
import org.apache.maven.model.resolution.UnresolvableModelException;

/** The dependencies that the poms in a local repository name, before a BOM changes them. */
final class PomRequests implements ModelResolver {
  /** The local repository. */
  private final Path repository;

  /** The dependencies of each library that was read. */
  private final Map<Coordinates, List<Dependency>> read = new ConcurrentHashMap<>();

  /** Applies the parents and properties of a pom. */
  private final DefaultModelBuilder builder = new DefaultModelBuilderFactory().newInstance();

  PomRequests(final Path repository) {
    this.repository = repository;
  }

  /** Returns nothing for a pom that Maven cannot read, as its resolver does. */
  List<Dependency> of(final Coordinates library) {
    return read.computeIfAbsent(library, this::dependencies);
  }

  private List<Dependency> dependencies(final Coordinates library) {
    try {
      final ModelBuildingRequest request =
          new DefaultModelBuildingRequest()
              .setModelSource(
                  resolveModel(library.getGroupId(), library.getArtifactId(), library.getVersion()))
              .setValidationLevel(ModelBuildingRequest.VALIDATION_LEVEL_MINIMAL)
              .setSystemProperties(System.getProperties())
              .setModelResolver(this);
      return builder.build(request).getEffectiveModel().getDependencies();
    } catch (ModelBuildingException | UnresolvableModelException error) {
      return List.of();
    }
  }

  @Override
  public FileModelSource resolveModel(
      final String group, final String artifact, final String version)
      throws UnresolvableModelException {
    final Path pom =
        repository
            .resolve(group.replace('.', '/'))
            .resolve(artifact)
            .resolve(version)
            .resolve(artifact + "-" + version + ".pom");
    if (!Files.exists(pom)) {
      throw new UnresolvableModelException("no file " + pom, group, artifact, version);
    }
    return new FileModelSource(pom.toFile());
  }

  @Override
  public FileModelSource resolveModel(final Parent parent) throws UnresolvableModelException {
    return resolveModel(parent.getGroupId(), parent.getArtifactId(), parent.getVersion());
  }

  @Override
  public FileModelSource resolveModel(final Dependency dependency)
      throws UnresolvableModelException {
    return resolveModel(
        dependency.getGroupId(), dependency.getArtifactId(), dependency.getVersion());
  }

  @Override
  public void addRepository(final Repository repository) {
    // Why: the local repository already holds every pom.
  }

  @Override
  public void addRepository(final Repository repository, final boolean replace) {
    // Why: the local repository already holds every pom.
  }

  @Override
  public ModelResolver newCopy() {
    return this;
  }
}
