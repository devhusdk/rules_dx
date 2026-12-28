package dx.quality.javac;

import dx.quality.worker.CompilerLoader;
import dx.quality.worker.Diagnostics;
import dx.quality.worker.Diagnostics.Entry;
import dx.quality.worker.Request;
import java.io.File;
import java.io.IOException;
import java.io.StringWriter;
import java.io.Writer;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import javax.tools.DiagnosticCollector;
import javax.tools.JavaCompiler;
import javax.tools.JavaFileObject;
import javax.tools.StandardJavaFileManager;
import javax.tools.StandardLocation;
import javax.tools.ToolProvider;

/** Runs javac up to flow analysis on a target's sources and renders a JSON log. */
public final class JavacCheck {
  /** The request keys a javac check accepts. */
  private static final String[] KEYS = {
    "source",
    "srcjar",
    "classpath",
    "bootclasspath",
    "errorpronepath",
    "processorpath",
    "processor",
    "javacopt",
    "errorprone"
  };

  private JavacCheck() {}

  /** Checks the request and returns the JSON log. */
  public static String check(final List<String> request) throws IOException {
    final Request parsed = Request.parse(request, KEYS);
    final JavaCompiler compiler = ToolProvider.getSystemJavaCompiler();
    if (compiler == null) {
      throw new IOException("the running JVM has no system java compiler");
    }
    final Path work = Files.createTempDirectory("javac_check");
    try {
      return CompilerLoader.within(
          parsed.all("errorpronepath"),
          loader -> run(compiler, parsed, work, loader),
          (urls, platform) ->
              URLClassLoader.newInstance(
                  urls.toArray(new URL[0]), ClassLoader.getSystemClassLoader()));
    } catch (ReflectiveOperationException err) {
      throw new IOException(err);
    } finally {
      Diagnostics.delete(work);
    }
  }

  private static String run(
      final JavaCompiler compiler,
      final Request request,
      final Path work,
      final ClassLoader plugins)
      throws IOException {
    final Path classes = Files.createDirectory(work.resolve("classes"));
    final Map<String, String> names = new ConcurrentHashMap<>();
    final List<String> inputs = new ArrayList<>(request.all("source"));
    int index = 0;
    for (final String srcjar : request.all("srcjar")) {
      inputs.addAll(
          Diagnostics.extract(
              srcjar, Files.createDirectory(work.resolve("srcjar" + index)), names, ".java"));
      index++;
    }
    final List<String> options = new ArrayList<>(request.all("javacopt"));
    final boolean werror = options.removeIf("-Werror"::equals);
    final List<String> args = JavacArguments.build(request, options, classes);
    final DiagnosticCollector<JavaFileObject> collector = new DiagnosticCollector<>();
    final StringWriter output = new StringWriter();
    int exit = compile(compiler, output, collector, request, args, inputs, plugins);
    final List<Entry> entries = JavacDiagnostics.convert(collector.getDiagnostics(), names);
    if (exit != 0 && !JavacDiagnostics.hasError(entries) && !output.toString().isBlank()) {
      entries.add(JavacDiagnostics.output(output.toString()));
    }
    if (werror && JavacDiagnostics.hasWarning(entries)) {
      entries.add(JavacDiagnostics.werror());
      exit = 1;
    }
    Diagnostics.sort(entries);
    return Diagnostics.render("javac", exit, entries);
  }

  private static int compile(
      final JavaCompiler compiler,
      final Writer output,
      final DiagnosticCollector<JavaFileObject> collector,
      final Request request,
      final List<String> args,
      final List<String> inputs,
      final ClassLoader plugins)
      throws IOException {
    try (StandardJavaFileManager files = PluginFileManager.open(collector, plugins)) {
      final List<Path> bootclasspath = paths(request, "bootclasspath");
      if (!bootclasspath.isEmpty()) {
        files.setLocationFromPaths(StandardLocation.PLATFORM_CLASS_PATH, bootclasspath);
      }
      files.setLocationFromPaths(StandardLocation.MODULE_PATH, paths(request, "classpath"));
      final List<File> units = inputs.stream().map(File::new).toList();
      final boolean succeeded =
          compiler
              .getTask(
                  output, files, collector, args, null, files.getJavaFileObjectsFromFiles(units))
              .call();
      return succeeded ? 0 : 1;
    }
  }

  private static List<Path> paths(final Request request, final String key) {
    return request.all(key).stream().map(Path::of).toList();
  }
}
