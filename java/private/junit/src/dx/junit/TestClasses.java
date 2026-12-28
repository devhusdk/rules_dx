package dx.junit;

import java.io.IOException;
import java.util.List;
import java.util.function.UnaryOperator;
import java.util.stream.Collectors;
import java.util.stream.Stream;

/** Selects the classes of a test that sets no test_class. */
final class TestClasses {
  /** The system property that names the classes to run. */
  private static final String SUITE = "bazel.test_suite";

  private TestClasses() {}

  /**
   * Adds the test classes of the jar that dx.test_jar names to bazel.test_suite. Without the jar or
   * a test class, the runner gets the class that the target names.
   */
  static void select(UnaryOperator<List<Class<?>>> tests)
      throws IOException, ReflectiveOperationException {
    String jar = System.getProperty("dx.test_jar");
    if (jar == null) {
      return;
    }
    String named = System.getProperty(SUITE);
    List<String> names =
        Stream.concat(Stream.of(named), JarClasses.topLevel(jar).stream())
            .distinct()
            .collect(Collectors.toList());
    ClassLoader loader = Thread.currentThread().getContextClassLoader();
    Stream.Builder<Class<?>> classes = Stream.builder();
    for (String name : names) {
      if (!name.equals(named) || exists(name, loader)) {
        classes.add(Class.forName(name, /* initialize= */ false, loader));
      }
    }
    String selected =
        tests.apply(classes.build().collect(Collectors.toList())).stream()
            .map(Class::getName)
            .collect(Collectors.joining(","));
    if (!selected.isEmpty()) {
      System.setProperty(SUITE, selected);
    }
  }

  private static boolean exists(String name, ClassLoader loader) {
    return loader.getResource(name.replace('.', '/') + ".class") != null;
  }
}
