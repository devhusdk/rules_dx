package dx.scala;

import java.io.IOException;
import java.lang.annotation.Annotation;
import java.lang.reflect.AnnotatedElement;
import java.lang.reflect.Modifier;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.function.Predicate;
import java.util.regex.Pattern;
import java.util.stream.Stream;
import sbt.testing.AnnotatedFingerprint;
import sbt.testing.Event;
import sbt.testing.Fingerprint;
import sbt.testing.Framework;
import sbt.testing.Logger;
import sbt.testing.Runner;
import sbt.testing.Selector;
import sbt.testing.Status;
import sbt.testing.SubclassFingerprint;
import sbt.testing.SuiteSelector;
import sbt.testing.Task;
import sbt.testing.TaskDef;

/** Runs the classes of a scala_test with the test framework that sbt would use. */
public final class SbtRunner {
  /** ScalaTest is last because every scala_test has it. */
  private static final List<String> FRAMEWORKS =
      List.of(
          "munit.Framework",
          "utest.runner.Framework",
          "org.specs2.runner.Specs2Framework",
          "zio.test.sbt.ZTestFramework",
          "weaver.framework.CatsEffect",
          "hedgehog.sbt.Framework",
          "minitest.runner.Framework",
          "com.novocode.junit.JUnitFramework",
          "com.github.sbt.junit.jupiter.api.JupiterFramework",
          "org.scalacheck.ScalaCheckFramework",
          "org.scalatest.tools.Framework");

  /** Ends the class name of a Scala object. */
  private static final String MODULE = "$";

  /** Loads the test classes. */
  private final ClassLoader loader = SbtRunner.class.getClassLoader();

  /** Whether a test failed. */
  private volatile boolean failed;

  private SbtRunner() {}

  /** Runs every test class in the test jar and exits. */
  public static void main(String[] args) {
    int status = 1;
    try {
      status = new SbtRunner().run(args);
    } catch (ReflectiveOperationException | IOException e) {
      System.getLogger(SbtRunner.class.getName())
          .log(System.Logger.Level.ERROR, "The tests did not run.", e);
    } finally {
      System.exit(status);
    }
  }

  private int run(String[] args) throws ReflectiveOperationException, IOException {
    Map<Framework, List<TaskDef>> found = discover();
    if (found.isEmpty()) {
      System.err.println(
          System.getenv("TEST_TARGET") + " contains no tests. Add one, or remove the target.");
      return 1;
    }
    Predicate<String> selected = selected();
    for (Map.Entry<Framework, List<TaskDef>> entry : found.entrySet()) {
      TaskDef[] definitions =
          entry.getValue().stream()
              .filter(definition -> selected.test(definition.fullyQualifiedName()))
              .toArray(TaskDef[]::new);
      if (definitions.length > 0) {
        Runner runner = entry.getKey().runner(args, new String[0], loader);
        execute(runner.tasks(definitions));
        System.out.println(runner.done());
      }
    }
    return failed ? 1 : 0;
  }

  private static Predicate<String> selected() {
    String only = System.getenv("TESTBRIDGE_TEST_ONLY");
    if (only == null || only.isEmpty()) {
      return name -> true;
    }
    return Pattern.compile(only.split("#", 2)[0]).asPredicate();
  }

  private Map<Framework, List<TaskDef>> discover()
      throws ReflectiveOperationException, IOException {
    List<Framework> frameworks = new ArrayList<>();
    for (String name : FRAMEWORKS) {
      try {
        frameworks.add(
            (Framework) Class.forName(name, true, loader).getConstructor().newInstance());
      } catch (ClassNotFoundException e) {
        continue;
      }
    }
    Map<Framework, List<TaskDef>> found = new LinkedHashMap<>();
    for (String name : TestJar.classes()) {
      Class<?> type = Class.forName(name, false, loader);
      if (type.isInterface() || Modifier.isAbstract(type.getModifiers())) {
        continue;
      }
      for (Framework framework : frameworks) {
        Fingerprint match = matching(framework, type);
        if (match != null) {
          String suite = isModule(type) ? name.substring(0, name.length() - 1) : name;
          found
              .computeIfAbsent(framework, key -> new ArrayList<>())
              .add(new TaskDef(suite, match, false, new Selector[] {new SuiteSelector()}));
          break;
        }
      }
    }
    return found;
  }

  private static boolean isModule(Class<?> type) {
    return type.getName().endsWith(MODULE);
  }

  private Fingerprint matching(Framework framework, Class<?> type) {
    for (Fingerprint fingerprint : framework.fingerprints()) {
      if (fingerprint instanceof SubclassFingerprint subclass && isSubclass(subclass, type)
          || fingerprint instanceof AnnotatedFingerprint annotated
              && isAnnotated(annotated, type)) {
        return fingerprint;
      }
    }
    return null;
  }

  private boolean isSubclass(SubclassFingerprint fingerprint, Class<?> type) {
    if (fingerprint.isModule() != isModule(type)) {
      return false;
    }
    if (!fingerprint.isModule()
        && fingerprint.requireNoArgConstructor()
        && Arrays.stream(type.getConstructors())
            .noneMatch(constructor -> constructor.getParameterCount() == 0)) {
      return false;
    }
    try {
      return Class.forName(fingerprint.superclassName(), false, loader).isAssignableFrom(type);
    } catch (ClassNotFoundException e) {
      return false;
    }
  }

  private static boolean isAnnotated(AnnotatedFingerprint fingerprint, Class<?> type) {
    return fingerprint.isModule() == isModule(type)
        && Stream.<AnnotatedElement>concat(Stream.of(type), Arrays.stream(type.getMethods()))
            .flatMap(element -> Arrays.stream(element.getAnnotations()))
            .map(Annotation::annotationType)
            .anyMatch(annotation -> annotation.getName().equals(fingerprint.annotationName()));
  }

  private void execute(Task... tasks) {
    for (Task task : tasks) {
      execute(task.execute(this::record, new Logger[] {new Console()}));
    }
  }

  private void record(Event event) {
    if (event.status() == Status.Error || event.status() == Status.Failure) {
      failed = true;
    }
  }

  /** Prints what a framework logs. */
  private static final class Console implements Logger {
    @Override
    public boolean ansiCodesSupported() {
      return false;
    }

    @Override
    public void error(String message) {
      System.out.println(message);
    }

    @Override
    public void warn(String message) {
      System.out.println(message);
    }

    @Override
    public void info(String message) {
      System.out.println(message);
    }

    @Override
    public void debug(String message) {}

    @Override
    public void trace(Throwable error) {
      error.printStackTrace(System.out);
    }
  }
}
