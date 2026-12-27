package dx.scala;

import com.google.devtools.build.runfiles.Runfiles;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.jar.JarEntry;
import java.util.jar.JarFile;

/** The jar that holds the classes of a scala_test. */
final class TestJar {
  /** The suffix of a class entry. */
  private static final String CLASS = ".class";

  /** The flag that comes before the path of the test jar. */
  private static final String RUNPATH = "-R";

  private TestJar() {}

  /** Returns the names of the top-level classes and objects in the jar. */
  static List<String> classes() throws IOException {
    Runfiles.Preloaded runfiles = Runfiles.preload();
    Path arguments =
        Path.of(runfiles.unmapped().rlocation(System.getProperty("RULES_SCALA_ARGS_FILE")));
    List<String> lines = Files.readAllLines(arguments, StandardCharsets.UTF_8);
    String jar = lines.get(lines.indexOf(RUNPATH) + 1);
    try (JarFile file = new JarFile(runfiles.unmapped().rlocation(jar))) {
      return file.stream()
          .map(JarEntry::getName)
          .filter(name -> name.endsWith(CLASS))
          .map(name -> name.substring(0, name.length() - CLASS.length()).replace('/', '.'))
          .filter(TestJar::isTopLevel)
          .sorted()
          .toList();
    }
  }

  private static boolean isTopLevel(String name) {
    int dollar = name.indexOf('$');
    return dollar < 0 || dollar == name.length() - 1;
  }
}
