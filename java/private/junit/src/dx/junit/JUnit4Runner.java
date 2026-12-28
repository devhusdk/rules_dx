package dx.junit;

import com.google.testing.junit.runner.BazelTestRunner;
import java.io.IOException;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.util.Arrays;
import java.util.List;
import java.util.Objects;
import java.util.Set;
import java.util.stream.Collectors;
import java.util.stream.Stream;
import junit.framework.TestCase;
import org.junit.runner.RunWith;
import org.junit.runners.Suite.SuiteClasses;

/** Runs every test class of a target with Bazel's JUnit 4 runner. */
public final class JUnit4Runner {
  private JUnit4Runner() {}

  /** Selects the test classes and runs them. */
  public static void main(String[] args) throws IOException, ReflectiveOperationException {
    TestClasses.select(JUnit4Runner::tests);
    BazelTestRunner.main(args);
  }

  /** Returns the classes with tests, without those that a suite among them runs. */
  private static List<Class<?>> tests(List<Class<?>> classes) {
    Set<Class<?>> inSuites =
        classes.stream()
            .map(type -> type.getAnnotation(SuiteClasses.class))
            .filter(Objects::nonNull)
            .flatMap(suite -> Arrays.stream(suite.value()))
            .collect(Collectors.toSet());
    return classes.stream()
        .filter(type -> !Modifier.isAbstract(type.getModifiers()))
        .filter(type -> !inSuites.contains(type))
        .filter(JUnit4Runner::holdsTests)
        .collect(Collectors.toList());
  }

  private static boolean holdsTests(Class<?> type) {
    return type.isAnnotationPresent(RunWith.class)
        || TestCase.class.isAssignableFrom(type)
        || Stream.<Class<?>>iterate(type, Objects::nonNull, Class::getSuperclass)
            .flatMap(parent -> Arrays.stream(parent.getDeclaredMethods()))
            .anyMatch(JUnit4Runner::isTest);
  }

  /** Accepts the tests of JUnit Jupiter too, so that the runner fails on them. */
  private static boolean isTest(Method method) {
    return Arrays.stream(method.getAnnotations())
        .map(annotation -> annotation.annotationType().getName())
        .anyMatch(name -> name.startsWith("org.junit.") && name.endsWith("Test"));
  }
}
