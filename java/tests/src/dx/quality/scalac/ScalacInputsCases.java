package dx.quality.scalac;

import static dx.quality.checktest.CheckTestSupport.SOURCE;
import static dx.quality.checktest.CheckTestSupport.with;
import static dx.quality.checktest.CheckTestSupport.write;
import static dx.quality.checktest.CompilerChecks.runfile;

import dx.quality.checktest.HeldInputs;
import java.io.File;
import java.io.IOException;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;

/** The case of both Scala compilers for the inputs a worker must not keep open. */
final class ScalacInputsCases {
  /** The request line prefix of one compiler jar. */
  private static final String COMPILER = "compiler=";

  private ScalacInputsCases() {}

  /**
   * Checks a source that calls {@code macro}, so that the compiler loads classes from the
   * classpath, with the wartremover plugin.
   */
  static void inputsAreReleased(
      final Path dir,
      final List<String> jars,
      final String main,
      final String macro,
      final String extraWarts)
      throws IOException {
    final Path held = Files.createDirectories(dir.resolve("held"));
    final Path source =
        write(held, "Held.scala", "object Held { def hello: String = macros.Hello.hello }\n");
    final List<String> request =
        List.of(
            SOURCE + source,
            "classpath=" + macroJar(held, jars, main, macro),
            "plugin=" + runfile("WARTREMOVER_JAR"),
            "warts=" + runfile("WARTS_CONFIG"),
            "warts=" + runfile(extraWarts));
    HeldInputs.releasedBy(ScalacCheck::check, held, with(request, jars));
  }

  private static Path macroJar(
      final Path dir, final List<String> jars, final String main, final String macro)
      throws IOException {
    final List<String> paths = new ArrayList<>();
    final List<URL> urls = new ArrayList<>();
    for (final String line : jars) {
      if (line.startsWith(COMPILER)) {
        paths.add(line.substring(COMPILER.length()));
        urls.add(Path.of(line.substring(COMPILER.length())).toUri().toURL());
      }
    }
    final Path jar = dir.resolve("macros.jar");
    final String[] args = {
      "-classpath",
      String.join(File.pathSeparator, paths),
      "-d",
      jar.toString(),
      write(dir, "Hello.scala", macro).toString(),
    };
    try (URLClassLoader loader =
        URLClassLoader.newInstance(
            urls.toArray(new URL[0]), ClassLoader.getPlatformClassLoader())) {
      loader.loadClass(main).getMethod("process", String[].class).invoke(null, (Object) args);
    } catch (ReflectiveOperationException err) {
      throw new IOException("cannot compile the macro", err);
    }
    return jar;
  }
}
