package dx.scala;

import java.io.IOException;
import java.lang.annotation.Annotation;
import java.lang.reflect.AnnotatedElement;
import java.lang.reflect.Modifier;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Optional;
import java.util.stream.Stream;
import sbt.testing.AnnotatedFingerprint;
import sbt.testing.Fingerprint;
import sbt.testing.Framework;
import sbt.testing.Selector;
import sbt.testing.SubclassFingerprint;
import sbt.testing.SuiteSelector;
import sbt.testing.TaskDef;

/** Finds the test classes in the test jar and the framework of each. */
final class Suites {
  /** ScalaTest is last because every scala_test has it. */
  private static final List<String> NAMES =
      List.of(
          "munit.Framework",
          "utest.runner.Framework",
          "org.specs2.runner.Specs2Framework",
          "zio.test.sbt.ZTestFramework",
          "weaver.framework.CatsEffect",
          "hedgehog.sbt.Framework",
          "minitest.runner.Framework",
          "verify.runner.Framework",
          "com.novocode.junit.JUnitFramework",
          "com.github.sbt.junit.jupiter.api.JupiterFramework",
          "org.scalacheck.ScalaCheckFramework",
          "org.scalatest.tools.Framework");

  /** Ends the class name of a Scala object. */
  private static final String MODULE = "$";

  /** What a test definition selects. */
  private static final Selector[] WHOLE_SUITE = {new SuiteSelector()};

  /** Loads the test classes. */
  private final ClassLoader loader;

  Suites(ClassLoader loader) {
    this.loader = loader;
  }

  /** A test class with the framework that runs it. */
  record Suite(Framework framework, TaskDef definition) {}

  /** Returns the test classes in the test jar. */
  List<Suite> all() throws ReflectiveOperationException, IOException {
    List<Framework> frameworks = frameworks();
    List<Suite> suites = new ArrayList<>();
    for (String name : TestJar.classes()) {
      Class<?> type = Class.forName(name, /* initialize= */ false, loader);
      if (!type.isInterface() && !Modifier.isAbstract(type.getModifiers())) {
        suite(type, frameworks).ifPresent(suites::add);
      }
    }
    return suites;
  }

  private List<Framework> frameworks() throws ReflectiveOperationException {
    List<Framework> frameworks = new ArrayList<>();
    for (String name : NAMES) {
      Optional<Class<?>> type = find(name);
      if (type.isPresent()) {
        frameworks.add(type.get().asSubclass(Framework.class).getConstructor().newInstance());
      }
    }
    return frameworks;
  }

  private Optional<Class<?>> find(String name) {
    try {
      return Optional.of(Class.forName(name, /* initialize= */ false, loader));
    } catch (ClassNotFoundException e) {
      return Optional.empty();
    }
  }

  private Optional<Suite> suite(Class<?> type, List<Framework> frameworks) {
    return frameworks.stream()
        .flatMap(
            framework ->
                Arrays.stream(framework.fingerprints())
                    .filter(fingerprint -> matches(fingerprint, type))
                    .map(fingerprint -> define(framework, fingerprint, type)))
        .findFirst();
  }

  private static Suite define(Framework framework, Fingerprint fingerprint, Class<?> type) {
    String name = type.getName();
    String suite = isModule(type) ? name.substring(0, name.length() - MODULE.length()) : name;
    return new Suite(
        framework, new TaskDef(suite, fingerprint, /* explicitlySpecified= */ false, WHOLE_SUITE));
  }

  private static boolean isModule(Class<?> type) {
    return type.getName().endsWith(MODULE);
  }

  private boolean matches(Fingerprint fingerprint, Class<?> type) {
    if (fingerprint instanceof SubclassFingerprint subclass) {
      return isSubclass(subclass, type);
    }
    return fingerprint instanceof AnnotatedFingerprint annotated && isAnnotated(annotated, type);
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
    return find(fingerprint.superclassName())
        .filter(parent -> parent.isAssignableFrom(type))
        .isPresent();
  }

  private static boolean isAnnotated(AnnotatedFingerprint fingerprint, Class<?> type) {
    return fingerprint.isModule() == isModule(type)
        && Stream.<AnnotatedElement>concat(Stream.of(type), Arrays.stream(type.getMethods()))
            .flatMap(element -> Arrays.stream(element.getAnnotations()))
            .map(Annotation::annotationType)
            .anyMatch(annotation -> annotation.getName().equals(fingerprint.annotationName()));
  }
}
