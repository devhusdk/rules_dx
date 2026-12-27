package dx.scala;

import java.io.FileDescriptor;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.PrintStream;
import java.nio.charset.Charset;
import java.util.List;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.function.Predicate;
import java.util.regex.Pattern;
import java.util.stream.Collectors;
import sbt.testing.Event;
import sbt.testing.Logger;
import sbt.testing.Runner;
import sbt.testing.Status;
import sbt.testing.Task;
import sbt.testing.TaskDef;

/** Runs the classes of a scala_test with the test framework that sbt would use. */
public final class SbtRunner {
  /** What a framework gets for its options. */
  private static final String[] NO_OPTIONS = {};

  /** Loads the test classes. */
  private final ClassLoader loader = Thread.currentThread().getContextClassLoader();

  /** Prints what the frameworks report. */
  private final PrintStream out;

  /** Whether a test failed. */
  private final AtomicBoolean failed = new AtomicBoolean();

  private SbtRunner(PrintStream out) {
    this.out = out;
  }

  /** Runs every test class in the test jar and exits. */
  public static void main(String[] args) {
    int status = 1;
    try (PrintStream out =
        new PrintStream(
            new FileOutputStream(FileDescriptor.out),
            /* autoFlush= */ true,
            Charset.defaultCharset())) {
      status = new SbtRunner(out).run(args);
    } catch (ReflectiveOperationException | IOException e) {
      System.getLogger(SbtRunner.class.getName())
          .log(System.Logger.Level.ERROR, "The tests did not run.", e);
    } finally {
      System.exit(status);
    }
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
      execute(task.execute(this::record, loggers));
    }
  }

  private void record(Event event) {
    if (event.status() == Status.Error || event.status() == Status.Failure) {
      failed.set(true);
    }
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
