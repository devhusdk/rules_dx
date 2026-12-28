package dx.scala;

import dx.junit.PlatformRunner;
import java.io.IOException;
import java.util.stream.Collectors;

/** Runs the classes of a scala_test on the JUnit Platform. */
public final class JUnitPlatformRunner {
  private JUnitPlatformRunner() {}

  /** Runs every top-level class in the test jar. */
  public static void main(String[] args) throws IOException, ReflectiveOperationException {
    System.setProperty(
        "bazel.test_suite",
        TestJar.classes().stream()
            .filter(name -> !name.endsWith("$"))
            .collect(Collectors.joining(",")));
    PlatformRunner.main(args);
  }
}
