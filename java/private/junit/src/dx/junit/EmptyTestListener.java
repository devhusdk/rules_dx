package dx.junit;

import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicReference;
import org.junit.platform.engine.DiscoverySelector;
import org.junit.platform.launcher.LauncherDiscoveryListener;
import org.junit.platform.launcher.LauncherDiscoveryRequest;
import org.junit.platform.launcher.TestExecutionListener;
import org.junit.platform.launcher.TestPlan;
import org.junit.platform.launcher.core.LauncherConfig;
import org.junit.platform.launcher.core.LauncherDiscoveryRequestBuilder;
import org.junit.platform.launcher.core.LauncherFactory;

/** Fails a console launcher run whose selectors hold no test when no filter is applied. */
public final class EmptyTestListener implements LauncherDiscoveryListener, TestExecutionListener {
  private static final AtomicReference<LauncherDiscoveryRequest> FIRST_REQUEST =
      new AtomicReference<>();
  private static final AtomicBoolean STARTED = new AtomicBoolean();

  @Override
  public void launcherDiscoveryStarted(LauncherDiscoveryRequest request) {
    FIRST_REQUEST.compareAndSet(null, request);
  }

  @Override
  public void testPlanExecutionStarted(TestPlan plan) {
    if (STARTED.getAndSet(true) || plan.containsTests() || unfilteredPlan().containsTests()) {
      return;
    }
    System.err.println(
        System.getenv("TEST_TARGET") + " contains no tests. Add one, or remove the target.");
    System.exit(1);
  }

  private static TestPlan unfilteredPlan() {
    LauncherDiscoveryRequest request = FIRST_REQUEST.get();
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
                .build());
  }
}
