package dx.java.maven;

import java.io.IOException;
import java.nio.file.Path;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.function.Consumer;
import org.apache.maven.model.Dependency;
import org.apache.maven.model.Parent;
import org.apache.maven.model.Repository;
import org.apache.maven.model.building.FileModelSource;
import org.apache.maven.model.resolution.ModelResolver;
import org.apache.maven.model.resolution.UnresolvableModelException;

/** Finds the poms that a pom file names, in the repository first. */
final class PomResolver implements ModelResolver {
  /** The pom files of the repository. */
  private final PomFiles files;

  /** Where the poms of other projects come from. */
  private final Repositories repositories;

  /** The addresses to try, in order, by repository name. */
  private final Map<String, String> urls;

  /** The poms that no repository gave a clear answer about. */
  private final Consumer<String> unfetched;

  PomResolver(
      final PomFiles files,
      final Repositories repositories,
      final Map<String, String> urls,
      final Consumer<String> unfetched) {
    this.unfetched = unfetched;
    this.files = files;
    this.repositories = repositories;
    this.urls = new LinkedHashMap<>(urls);
  }

  @Override
  public FileModelSource resolveModel(
      final String group, final String artifact, final String version)
      throws UnresolvableModelException {
    final Path own = files.pom(group + ":" + artifact);
    if (own != null) {
      return new FileModelSource(own.toFile());
    }
    final String name = String.join(":", group, artifact, version);
    try {
      final Path pom = repositories.pom(urls.values(), group, artifact, version);
      if (pom != null) {
        return new FileModelSource(pom.toFile());
      }
    } catch (Unfetched error) {
      unfetched.accept(name + ": " + error.getMessage());
      throw unreadable(group, artifact, version, error);
    } catch (IOException error) {
      throw unreadable(group, artifact, version, error);
    }
    throw new UnresolvableModelException(
        "no repository has the pom of " + name, group, artifact, version);
  }

  private static UnresolvableModelException unreadable(
      final String group, final String artifact, final String version, final IOException error) {
    final String name = String.join(":", group, artifact, version);
    return new UnresolvableModelException(
        "could not read the pom of " + name + ": " + error.getMessage(),
        group,
        artifact,
        version,
        error);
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
    urls.putIfAbsent(repository.getId(), repositories.mirrored(repository));
  }

  @Override
  public void addRepository(final Repository repository, final boolean replace) {
    if (replace) {
      urls.put(repository.getId(), repositories.mirrored(repository));
    } else {
      addRepository(repository);
    }
  }

  @Override
  public ModelResolver newCopy() {
    return new PomResolver(files, repositories, urls, unfetched);
  }
}
