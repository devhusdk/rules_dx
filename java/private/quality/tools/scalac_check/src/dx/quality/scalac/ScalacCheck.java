package dx.quality.scalac;

import dx.quality.host.CompilerRun;
import dx.quality.worker.Diagnostics;
import dx.quality.worker.Diagnostics.Entry;
import dx.quality.worker.Request;
import java.io.File;
import java.io.IOException;
import java.lang.reflect.InvocationTargetException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.concurrent.ConcurrentHashMap;

/** Runs scalac on a target's sources without keeping classes and renders a JSON log. */
public final class ScalacCheck {

  /** Code of the error reported when {@code -Werror} turned warnings into a failure. */
  static final String WERROR_CODE = "scalac.warnings.as.errors";

  /** Code of the dependency analyzer warning about a direct dependency the sources never use. */
  static final String UNUSED_DEP_CODE = "scalac.unused.dep";

  /** Code of the dependency analyzer warning about a used dependency the rule does not list. */
  static final String MISSING_DEP_CODE = "scalac.missing.dep";

  /** Code of every scalac diagnostic: Scala 2 has no diagnostic ids. */
  static final String GENERIC_CODE = "scalac";

  /** The analyzer option. */
  private static final String ANALYZER_OPTION = "-P:dependency-analyzer:";

  /** The wartremover option. */
  private static final String WART_OPTION = "-P:wartremover:traverser:";

  /** The property with which both compilers close each classpath jar once they read it. */
  private static final String CLOSE_JARS = "scala.classpath.closeZip";

  /** The request keys a scalac check accepts. */
  private static final String[] KEYS = {
    "source",
    "srcjar",
    "classpath",
    "compiler",
    "plugin",
    "analyzer",
    "direct",
    "warts",
    "scalacopt"
  };

  private ScalacCheck() {}

  /** Checks the request and returns the JSON log. */
  public static String check(final List<String> request) throws IOException {
    final Request parsed = Request.parse(request, KEYS);
    final List<String> compiler = parsed.all("compiler");
    if (compiler.isEmpty()) {
      throw new IOException("request has no compiler= jars");
    }
    final Path work = Files.createTempDirectory("scalac_check");
    try {
      final Map<String, String> names = new ConcurrentHashMap<>();
      final List<String> inputs = new ArrayList<>(parsed.all("source"));
      int index = 0;
      for (final String srcjar : parsed.all("srcjar")) {
        final Path extracted = Files.createDirectory(work.resolve("srcjar" + index));
        index++;
        inputs.addAll(Diagnostics.extract(srcjar, extracted, names, ".scala", ".java"));
      }
      final List<Entry> entries = new ArrayList<>();
      final int exit = run(compiler, arguments(parsed, work), inputs, entries, names);
      Diagnostics.sort(entries);
      return Diagnostics.render("scalac", exit, entries);
    } finally {
      Diagnostics.delete(work);
    }
  }

  private static List<String> arguments(final Request request, final Path work) throws IOException {
    final Path classes = Files.createDirectory(work.resolve("classes"));
    final List<String> args = new ArrayList<>(request.all("scalacopt"));
    args.addAll(List.of("-d", classes.toString()));
    args.addAll(List.of("-classpath", String.join(File.pathSeparator, request.all("classpath"))));
    for (final String plugin : request.all("plugin")) {
      args.add("-Xplugin:" + plugin);
    }
    final List<String> analyzer = request.all("analyzer");
    final List<String> direct = request.all("direct");
    if (analyzer.isEmpty() && !direct.isEmpty()) {
      throw new IOException("request has direct= lines but no analyzer= jars");
    }
    if (!analyzer.isEmpty()) {
      args.add("-Xplugin:" + String.join(File.pathSeparator, analyzer));
      args.addAll(directOptions(direct));
    }
    final List<String> warts = new ArrayList<>();
    for (final String file : request.all("warts")) {
      warts.addAll(wartNames(Path.of(file)));
    }
    for (final String wart : warts) {
      args.add(WART_OPTION + "org.wartremover.warts." + wart);
    }
    if (!warts.isEmpty()) {
      args.add("-P:wartremover:on-wart-load-error:failure");
    }
    return args;
  }

  static List<String> wartNames(final Path file) throws IOException {
    final List<String> names = new ArrayList<>();
    for (final String line : Files.readAllLines(file)) {
      final String name = line.strip();
      if (!name.isEmpty()) {
        names.add(name);
      }
    }
    return names;
  }

  static List<String> directOptions(final List<String> direct) throws IOException {
    final List<String> jars = new ArrayList<>();
    final List<String> targets = new ArrayList<>();
    for (final String value : direct) {
      final int tab = value.lastIndexOf('\t');
      if (tab < 0) {
        throw new IOException("malformed direct= value: " + value);
      }
      jars.add(value.substring(0, tab));
      targets.add(value.substring(tab + 1));
    }
    return List.of(
        ANALYZER_OPTION + "direct-jars:" + String.join(";", jars),
        ANALYZER_OPTION + "direct-targets:" + String.join(";", targets));
  }

  private static int run(
      final List<String> compilerJars,
      final List<String> args,
      final List<String> inputs,
      final List<Entry> entries,
      final Map<String, String> names)
      throws IOException {
    System.setProperty(CLOSE_JARS, "true");
    try {
      return CompilerRun.within(
          compilerJars,
          loader -> {
            if (Scala3Frontend.present(loader)) {
              Scala3Frontend.compile(loader, args, inputs, entries, names);
            } else {
              Scala2Frontend.compile(loader, args, inputs, entries, names);
            }
            return settle(entries);
          });
    } catch (InvocationTargetException err) {
      throw new IOException("scalac failed: " + err.getCause(), err.getCause());
    } catch (ReflectiveOperationException err) {
      throw new IOException("the compiler jars do not look like scalac 2.13 or dotc: " + err, err);
    }
  }

  static int settle(final List<Entry> entries) {
    boolean onlyDeps = true;
    for (final Entry entry : entries) {
      if (Objects.equals(entry.severity(), "warning")
          && !Objects.equals(entry.code(), UNUSED_DEP_CODE)
          && !Objects.equals(entry.code(), MISSING_DEP_CODE)) {
        onlyDeps = false;
      }
    }
    if (onlyDeps) {
      entries.removeIf(entry -> Objects.equals(entry.code(), WERROR_CODE));
    }
    for (final Entry entry : entries) {
      if (Objects.equals(entry.severity(), "error")) {
        return 1;
      }
    }
    return 0;
  }

  static String codeOf(final String severity, final String file, final String message) {
    if (Objects.equals(severity, "error") && file.isEmpty() && message.contains("-Werror")) {
      return WERROR_CODE;
    }
    final boolean target = Objects.equals(severity, "warning") && message.startsWith("Target '");
    if (target && file.isEmpty() && message.contains("is specified as a dependency to")) {
      return UNUSED_DEP_CODE;
    }
    if (target && message.contains("is used but isn't explicitly declared")) {
      return MISSING_DEP_CODE;
    }
    return GENERIC_CODE;
  }

  static String relativeToWorkingDirectory(final String path) {
    final String cwd = Path.of("").toAbsolutePath().toString() + File.separator;
    return path.startsWith(cwd) ? path.substring(cwd.length()) : path;
  }
}
