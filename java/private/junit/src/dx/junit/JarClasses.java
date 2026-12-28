package dx.junit;

import com.google.devtools.build.runfiles.Runfiles;
import java.io.IOException;
import java.util.List;
import java.util.jar.JarEntry;
import java.util.jar.JarFile;
import java.util.stream.Collectors;

/** Lists the classes of a jar in the runfiles. */
public final class JarClasses {
  /** The suffix of a class entry. */
  private static final String CLASS = ".class";

  private JarClasses() {}

  /** Returns the names of the top-level classes and objects in the jar. */
  public static List<String> topLevel(String jar) throws IOException {
    try (JarFile file = new JarFile(Runfiles.preload().unmapped().rlocation(jar))) {
      return file.stream()
          .map(JarEntry::getName)
          .filter(name -> name.endsWith(CLASS))
          .map(name -> name.substring(0, name.length() - CLASS.length()).replace('/', '.'))
          .filter(JarClasses::isTopLevel)
          .sorted()
          .collect(Collectors.toList());
    }
  }

  private static boolean isTopLevel(String name) {
    int dollar = name.indexOf('$');
    return !name.endsWith("-info") && (dollar < 0 || dollar == name.length() - 1);
  }
}
