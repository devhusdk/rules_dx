package dx.java.lock;

import com.github.bazelbuild.rules_jvm_external.resolver.ResolutionRequest;
import com.github.bazelbuild.rules_jvm_external.resolver.ResolutionResult;
import com.github.bazelbuild.rules_jvm_external.resolver.Resolver;
import java.util.Objects;
import java.util.concurrent.CompletableFuture;
import java.util.stream.Stream;
import org.eclipse.aether.collection.UnsolvableVersionConflictException;

/** Takes the highest version of a library when no version is in all the ranges that name it. */
final class PinningResolver implements Resolver {
  /** The resolver of Maven. */
  private final Resolver maven;

  PinningResolver(final Resolver maven) {
    this.maven = maven;
  }

  @Override
  public String getName() {
    return maven.getName();
  }

  @Override
  public ResolutionResult resolve(final ResolutionRequest request) {
    request.useUnsafeSharedCache(true);
    final Pins pins = new Pins(request.getLocalCache(getName()));
    CompletableFuture<ResolutionResult> attempt = attempt(request);
    while (raise(pins, attempt.handle((result, error) -> error).join())) {
      attempt = attempt(withBom(request, pins.write()));
    }
    return attempt.join();
  }

  private CompletableFuture<ResolutionResult> attempt(final ResolutionRequest request) {
    return CompletableFuture.supplyAsync(() -> maven.resolve(request), Runnable::run);
  }

  private static boolean raise(final Pins pins, final Throwable error) {
    return Stream.iterate(error, Objects::nonNull, Throwable::getCause)
        .filter(UnsolvableVersionConflictException.class::isInstance)
        .map(UnsolvableVersionConflictException.class::cast)
        .flatMap(conflict -> conflict.getPaths().stream())
        .map(path -> path.get(path.size() - 1).getArtifact())
        .map(pins::raise)
        .reduce(false, Boolean::logicalOr);
  }

  private static ResolutionRequest withBom(final ResolutionRequest request, final String bom) {
    final ResolutionRequest extended = new ResolutionRequest().useUnsafeSharedCache(true);
    request.getRepositories().forEach(extended::addRepository);
    request.getDependencies().forEach(extended::addArtifact);
    request.getBoms().forEach(extended::addBom);
    request.getGlobalExclusions().forEach(extended::exclude);
    return extended.addBom(bom);
  }
}
