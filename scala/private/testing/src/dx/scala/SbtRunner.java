package dx.scala;

import dx.junit.OpenStream;
import dx.junit.PrematureExit;
import dx.junit.TestReport;
import dx.junit.TestReport.TestCase;
import java.io.IOException;
import java.io.PrintStream;
import java.time.Duration;
import java.util.List;
import java.util.Optional;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.function.Predicate;
import java.util.regex.Pattern;
import java.util.stream.Collectors;
import sbt.testing.Event;
import sbt.testing.Logger;
import sbt.testing.NestedTestSelector;
import sbt.testing.Runner;
import sbt.testing.Selector;
import sbt.testing.Status;
import sbt.testing.Task;
import sbt.testing.TaskDef;
import sbt.testing.TestSelector;

/** Runs the classes of a scala_test with the test framework that sbt would use. */
public final class SbtRunner {
  /** What a framework gets for its options. */
  private static final String[] NO_OPTIONS = {};

  /** Loads the test classes. */
  private final ClassLoader loader = Thread.currentThread().getContextClassLoader();

  /** Prints what the frameworks report. */
  private final PrintStream out;

  /** Collects the results for Bazel. */
  private final TestReport report = new TestReport();

  /** Whether a test failed. */
  private final AtomicBoolean failed = new AtomicBoolean();

  private SbtRunner(PrintStream out) {
    this.out = out;
  }

  /** Runs every test class in the test jar and exits. */
  public static void main(String[] args) throws IOException {
    int status = 1;
    PrematureExit.arm();
    try {
      status = new SbtRunner(OpenStream.keepStandardStreams()).run(args);
    } catch (ReflectiveOperationException | IOException e) {
      System.getLogger(SbtRunner.class.getName())
          .log(System.Logger.Level.ERROR, "The tests did not run.", e);
    } finally {
      PrematureExit.disarm();
    }
    System.exit(status);
  }

  private int run(String... args) throws ReflectiveOperationException, IOException {
    List<Suites.Suite> suites = new Suites(loader).all();
    if (suites.isEmpty()) {
      out.println(
          System.getenv("TEST_TARGET") + " contains no tests. Add one, or remove the target.");
      return 1;
    }
    Predicate<String> selected = selected();
    suites.stream()
        .filter(suite -> selected.test(suite.definition().fullyQualifiedName()))
        .collect(
            Collectors.groupingBy(
                Suites.Suite::framework,
                Collectors.mapping(Suites.Suite::definition, Collectors.toList())))
        .forEach(
            (framework, definitions) -> {
              Runner runner = framework.runner(args, NO_OPTIONS, loader);
              execute(runner.tasks(definitions.toArray(TaskDef[]::new)));
              out.println(runner.done());
            });
    report.write();
    return failed.get() ? 1 : 0;
  }

  private static Predicate<String> selected() {
    String only = System.getenv("TESTBRIDGE_TEST_ONLY");
    if (only == null || only.isEmpty()) {
      return name -> true;
    }
    return Pattern.compile(only.split("#", 2)[0]).asPredicate();
  }

  private void execute(Task... tasks) {
    Logger[] loggers = {new Console(out)};
    for (Task task : tasks) {
      String suite = task.taskDef().fullyQualifiedName();
      execute(task.execute(event -> record(suite, event), loggers));
    }
  }

  private void record(String suite, Event event) {
    if (event.status() == Status.Error || event.status() == Status.Failure) {
      failed.set(true);
    }
    Optional<Throwable> thrown =
        event.throwable().isDefined() ? Optional.of(event.throwable().get()) : Optional.empty();
    report.add(
        new TestCase(
            suite,
            name(suite, event.selector()),
            Duration.ofMillis(Math.max(event.duration(), 0)),
            status(event.status()),
            thrown.map(TestReport::message).orElse(""),
            thrown));
  }

  private static TestReport.Status status(Status status) {
    return switch (status) {
      case Success -> TestReport.Status.PASSED;
      case Error -> TestReport.Status.ERROR;
      case Failure -> TestReport.Status.FAILURE;
      case Skipped, Ignored, Canceled, Pending -> TestReport.Status.SKIPPED;
    };
  }

  /** Returns the name of a test without its class, which some frameworks put in front. */
  private static String name(String suite, Selector selector) {
    String name = suite;
    if (selector instanceof TestSelector test) {
      name = test.testName();
    } else if (selector instanceof NestedTestSelector test) {
      name = test.testName();
    }
    String prefix = suite + ".";
    return name.startsWith(prefix) ? name.substring(prefix.length()) : name;
  }

  /** Prints what a framework logs. */
  private record Console(PrintStream out) implements Logger {
    @Override
    public boolean ansiCodesSupported() {
      return false;
    }

    @Override
    public void error(String message) {
      out.println(message);
    }

    @Override
    public void warn(String message) {
      out.println(message);
    }

    @Override
    public void info(String message) {
      out.println(message);
    }

    @Override
    public void debug(String message) {
      System.getLogger(SbtRunner.class.getName()).log(System.Logger.Level.DEBUG, message);
    }

    @Override
    public void trace(Throwable error) {
      error.printStackTrace(out);
    }
  }
}
