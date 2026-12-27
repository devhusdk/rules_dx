package dx.junit;

import dx.junit.TestReport.Status;
import dx.junit.TestReport.TestCase;
import java.time.Duration;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicReference;
import java.util.function.Consumer;
import java.util.stream.Stream;
import org.junit.platform.engine.TestExecutionResult;
import org.junit.platform.engine.TestSource;
import org.junit.platform.engine.support.descriptor.ClassSource;
import org.junit.platform.engine.support.descriptor.MethodSource;
import org.junit.platform.launcher.TestExecutionListener;
import org.junit.platform.launcher.TestIdentifier;
import org.junit.platform.launcher.TestPlan;

/** Reports the tests that the JUnit Platform runs. */
final class ReportListener implements TestExecutionListener {
  /** Ends the reporting name of a method without parameters. */
  private static final String NO_PARAMETERS = "()";

  /** Where the results go. */
  private final Consumer<TestCase> report;

  /** When each test started, in nanoseconds. */
  private final Map<TestIdentifier, Long> started = new ConcurrentHashMap<>();

  /** The tests that the report has. */
  private final Set<TestIdentifier> reported = ConcurrentHashMap.newKeySet();

  /** The tests of the run. */
  private final AtomicReference<TestPlan> plan = new AtomicReference<>();

  ReportListener(Consumer<TestCase> report) {
    this.report = report;
  }

  @Override
  public void testPlanExecutionStarted(TestPlan testPlan) {
    plan.set(testPlan);
  }

  @Override
  public void executionStarted(TestIdentifier test) {
    started.put(test, System.nanoTime());
  }

  @Override
  public void executionSkipped(TestIdentifier test, String reason) {
    skip(test, reason, Optional.empty());
  }

  @Override
  public void executionFinished(TestIdentifier test, TestExecutionResult result) {
    Optional<Throwable> thrown = result.getThrowable();
    String message = thrown.map(TestReport::message).orElse("");
    TestExecutionResult.Status status = result.getStatus();
    if (status == TestExecutionResult.Status.FAILED) {
      add(test, thrown.map(Status::of).orElse(Status.FAILURE), message, thrown);
    } else if (status == TestExecutionResult.Status.ABORTED) {
      skip(test, message, thrown);
    } else if (test.isTest()) {
      add(test, Status.PASSED, message, thrown);
    }
  }

  /** Reports the tests in a test or container that have no result. */
  private void skip(TestIdentifier parent, String reason, Optional<Throwable> thrown) {
    Stream.concat(Stream.of(parent), plan.get().getDescendants(parent).stream())
        .filter(TestIdentifier::isTest)
        .filter(test -> !reported.contains(test))
        .forEach(test -> add(test, Status.SKIPPED, reason, thrown));
  }

  private void add(TestIdentifier test, Status status, String message, Optional<Throwable> thrown) {
    reported.add(test);
    long now = System.nanoTime();
    Duration time = Duration.ofNanos(now - started.getOrDefault(test, now));
    report.accept(new TestCase(className(test), name(test), time, status, message, thrown));
  }

  /** Returns the name that a test filter matches, without the class. */
  private static String name(TestIdentifier test) {
    String name = test.getLegacyReportingName();
    return name.endsWith(NO_PARAMETERS)
        ? name.substring(0, name.length() - NO_PARAMETERS.length())
        : name;
  }

  /** Returns the class of a test or of the nearest container that has one. */
  private String className(TestIdentifier test) {
    return Stream.iterate(
            Optional.of(test), Optional::isPresent, child -> child.flatMap(plan.get()::getParent))
        .flatMap(Optional::stream)
        .flatMap(entry -> entry.getSource().stream())
        .flatMap(source -> className(source).stream())
        .findFirst()
        .orElse("");
  }

  private static Optional<String> className(TestSource source) {
    if (source instanceof MethodSource method) {
      return Optional.of(method.getClassName());
    }
    return source instanceof ClassSource type ? Optional.of(type.getClassName()) : Optional.empty();
  }
}
