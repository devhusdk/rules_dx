package dx.junit;

import java.io.IOException;
import java.io.UncheckedIOException;
import java.util.concurrent.atomic.AtomicReference;
import org.junit.platform.launcher.TestExecutionListener;
import org.junit.platform.launcher.TestPlan;

/** Fails a JVM that ends while the tests of its first test plan run. */
public final class ConsoleExitGuard implements TestExecutionListener {
  /** The plan of the first execution; later ones belong to the tests themselves. */
  private static final AtomicReference<TestPlan> FIRST = new AtomicReference<>();

  @Override
  public void testPlanExecutionStarted(TestPlan plan) {
    if (FIRST.compareAndSet(null, plan)) {
      try {
        PrematureExit.arm();
      } catch (IOException error) {
        throw new UncheckedIOException(error);
      }
    }
  }

  @Override
  public void testPlanExecutionFinished(TestPlan plan) {
    if (plan.equals(FIRST.get())) {
      try {
        PrematureExit.disarm();
      } catch (IOException error) {
        throw new UncheckedIOException(error);
      }
    }
  }
}
