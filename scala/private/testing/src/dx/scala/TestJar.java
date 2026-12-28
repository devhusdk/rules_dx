package dx.scala;

import com.google.devtools.build.runfiles.Runfiles;
import dx.junit.JarClasses;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

/** The jar that holds the classes of a scala_test. */
final class TestJar {
  /** The flag that comes before the path of the test jar. */
  private static final String RUNPATH = "-R";

  private TestJar() {}

  /** Returns the names of the top-level classes and objects in the jar. */
  static List<String> classes() throws IOException {
    Path arguments =
        Path.of(
            Runfiles.preload().unmapped().rlocation(System.getProperty("RULES_SCALA_ARGS_FILE")));
    List<String> lines = Files.readAllLines(arguments, StandardCharsets.UTF_8);
    return JarClasses.topLevel(lines.get(lines.indexOf(RUNPATH) + 1));
  }
}
