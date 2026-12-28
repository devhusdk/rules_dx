package dx.bench;

import java.io.IOException;
import java.util.concurrent.atomic.AtomicBoolean;
import org.openjdk.jmh.annotations.Benchmark;
import org.openjdk.jmh.runner.RunnerException;

/** Self-checking test for {@link JmhRunner}; exits non-zero on the first failed expectation. */
public class JmhRunnerTest {
  /** Whether the benchmark ran. */
  private static final AtomicBoolean HAS_RUN = new AtomicBoolean();

  /** Throws from the second run on. */
  @Benchmark
  public void runOnce() {
    if (HAS_RUN.getAndSet(true)) {
      throw new IllegalStateException("second run");
    }
  }

  /** Runs the program. */
  public static void main(final String[] args) throws IOException, RunnerException {
    JmhRunner.main(args);
    expect(HAS_RUN.get(), "one run without DX_BENCH");
    boolean isRejected = false;
    try {
      JmhRunner.main(args);
    } catch (RunnerException err) {
      isRejected = true;
    }
    expect(isRejected, "a throwing benchmark fails the run");
  }

  private static void expect(final boolean isMet, final String what) {
    if (!isMet) {
      throw new AssertionError(what);
    }
  }
}
