package dx.java.lock;

import com.github.bazelbuild.rules_jvm_external.Coordinates;
import com.github.bazelbuild.rules_jvm_external.resolver.Artifact;
import com.github.bazelbuild.rules_jvm_external.resolver.Conflict;
import com.github.bazelbuild.rules_jvm_external.resolver.ResolutionRequest;
import com.github.bazelbuild.rules_jvm_external.resolver.ResolutionResult;
import com.github.bazelbuild.rules_jvm_external.resolver.Resolver;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import java.util.concurrent.CompletableFuture;
import java.util.stream.Collectors;
import java.util.stream.Stream;
import org.apache.maven.artifact.versioning.ComparableVersion;
import org.apache.maven.model.Dependency;
import org.eclipse.aether.collection.UnsolvableVersionConflictException;

/** Takes the highest version of a library where the rule asks for it or no version fits all. */
final class PinningResolver implements Resolver {
  /** The resolver of Maven. */
  private final Resolver maven;

  /** Which version of a library wins. */
  private final Rule rule;

  PinningResolver(final Resolver maven, final Rule rule) {
    this.maven = maven;
    this.rule = rule;
  }

  @Override
  public String getName() {
    return maven.getName();
  }

  @Override
  public ResolutionResult resolve(final ResolutionRequest request) {
    request.useUnsafeSharedCache(true);
    final Path repository = request.getLocalCache(getName());
    final Pins pins = new Pins(repository);
    final PomRequests poms = new PomRequests(repository);
    final Set<String> listed =
        request.getDependencies().stream()
            .map(Artifact::getCoordinates)
            .filter(library -> !library.getVersion().isEmpty())
            .map(PinningResolver::name)
            .collect(Collectors.toSet());
    CompletableFuture<ResolutionResult> attempt = attempt(request);
    while (pins.raise(
        attempt
            .handle(
                (result, error) -> error == null ? tooLow(result, poms, listed) : unsolvable(error))
            .join())) {
      attempt = attempt(withBom(request, pins.write()));
    }
    return attempt.join();
  }

  private CompletableFuture<ResolutionResult> attempt(final ResolutionRequest request) {
    return CompletableFuture.supplyAsync(() -> maven.resolve(request), Runnable::run);
  }

  private static List<Dependency> unsolvable(final Throwable error) {
    return Stream.iterate(error, Objects::nonNull, Throwable::getCause)
        .filter(UnsolvableVersionConflictException.class::isInstance)
        .map(UnsolvableVersionConflictException.class::cast)
        .flatMap(conflict -> conflict.getPaths().stream())
        .map(path -> path.get(path.size() - 1).getArtifact())
        .map(
            asked ->
                Pins.dependency(
                    asked.getGroupId(),
                    asked.getArtifactId(),
                    asked.getExtension(),
                    asked.getClassifier(),
                    asked.getVersion()))
        .toList();
  }

  /** Returns what asks for a library that has a lower version than one of its users names. */
  private List<Dependency> tooLow(
      final ResolutionResult result, final PomRequests poms, final Set<String> listed) {
    if (rule == Rule.NEAREST) {
      return List.of();
    }
    final Map<String, ComparableVersion> chosen =
        result.getResolution().nodes().stream()
            .collect(
                Collectors.toMap(
                    PinningResolver::name,
                    library -> new ComparableVersion(library.getVersion()),
                    (first, second) -> first));
    return Stream.concat(
            result.getConflicts().stream().map(Conflict::getRequested).map(Pins::dependency),
            result.getResolution().nodes().stream()
                .flatMap(library -> named(result, poms, library)))
        .filter(asked -> !listed.contains(Pins.name(asked)))
        // Why: a conflict can name a library that moved and is in the graph under another name.
        .filter(asked -> chosen.containsKey(Pins.name(asked)))
        .collect(Collectors.groupingBy(Pins::name))
        .entrySet()
        .stream()
        .filter(
            library ->
                library.getValue().stream()
                    .flatMap(asked -> Pins.version(asked).stream())
                    .anyMatch(version -> version.compareTo(chosen.get(library.getKey())) > 0))
        .flatMap(library -> library.getValue().stream())
        .toList();
  }

  private static Stream<Dependency> named(
      final ResolutionResult result, final PomRequests poms, final Coordinates library) {
    final Set<String> used =
        result.getResolution().successors(library).stream()
            .map(PinningResolver::name)
            .collect(Collectors.toSet());
    return poms.of(library).stream().filter(asked -> used.contains(Pins.name(asked)));
  }

  private static String name(final Coordinates library) {
    return library.getGroupId() + ":" + library.getArtifactId();
  }

  private static ResolutionRequest withBom(final ResolutionRequest request, final String bom) {
    final ResolutionRequest extended = new ResolutionRequest().useUnsafeSharedCache(true);
    request.getRepositories().forEach(extended::addRepository);
    request.getDependencies().forEach(extended::addArtifact);
    request.getBoms().forEach(extended::addBom);
    request.getGlobalExclusions().forEach(extended::exclude);
    return extended.addBom(bom);
  }

  /** Which version of a library wins when its users name different ones. */
  enum Rule {
    /** The highest version, as in Gradle and sbt. */
    HIGHEST,
    /** The version with the fewest steps from the catalog, as in Maven. */
    NEAREST
  }
}
