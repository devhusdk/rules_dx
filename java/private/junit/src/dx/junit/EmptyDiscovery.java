package dx.junit;

import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicReference;
import org.junit.platform.commons.JUnitException;
import org.junit.platform.engine.DiscoverySelector;
import org.junit.platform.engine.FilterResult;
import org.junit.platform.engine.TestDescriptor;
import org.junit.platform.launcher.LauncherDiscoveryListener;
import org.junit.platform.launcher.LauncherDiscoveryRequest;
import org.junit.platform.launcher.PostDiscoveryFilter;
import org.junit.platform.launcher.core.LauncherConfig;
import org.junit.platform.launcher.core.LauncherDiscoveryRequestBuilder;
import org.junit.platform.launcher.core.LauncherFactory;

/** Fails the first discovery of a JVM when its selectors hold no test, with or without filters. */
public final class EmptyDiscovery implements LauncherDiscoveryListener, PostDiscoveryFilter {
  /** The request of the first discovery; later ones belong to the tests themselves. */
  private static final AtomicReference<LauncherDiscoveryRequest> FIRST = new AtomicReference<>();

  /** Whether a test got through the filters. */
  private static final AtomicBoolean FOUND = new AtomicBoolean();

  @Override
  public void launcherDiscoveryStarted(LauncherDiscoveryRequest request) {
    FIRST.compareAndSet(null, request);
  }

  @Override
  public FilterResult apply(TestDescriptor descriptor) {
    if (TestDescriptor.containsTests(descriptor)) {
      FOUND.set(true);
    }
    return FilterResult.included("not a filter");
  }

  @Override
  public void launcherDiscoveryFinished(LauncherDiscoveryRequest request) {
    if (request.equals(FIRST.get()) && !FOUND.get() && !holdsTests(request)) {
      throw new JUnitException(
          System.getenv("TEST_TARGET")
              + " contains no tests. Add one, or remove the target. "
              + "If dx generate writes the target again, exclude the source file "
              + "with \"# gazelle:exclude <file>\" in the BUILD file.");
    }
  }

  /** Discovers the selectors of a request again, without its filters. */
  private static boolean holdsTests(LauncherDiscoveryRequest request) {
    LauncherConfig config =
        LauncherConfig.builder()
            .enableLauncherDiscoveryListenerAutoRegistration(false)
            .enableLauncherSessionListenerAutoRegistration(false)
            .enablePostDiscoveryFilterAutoRegistration(false)
            .enableTestExecutionListenerAutoRegistration(false)
            .build();
    return LauncherFactory.create(config)
        .discover(
            LauncherDiscoveryRequestBuilder.request()
                .selectors(request.getSelectorsByType(DiscoverySelector.class))
                .parentConfigurationParameters(request.getConfigurationParameters())
                .build())
        .containsTests();
  }
}
