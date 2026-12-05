package dx.quality.scalac;

import dx.quality.worker.CompilerLoader;
import dx.quality.worker.Diagnostics;
import dx.quality.worker.Diagnostics.Entry;
import java.io.File;
import java.io.IOException;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;

/**
 * Runs scalac on a target's sources without keeping classes and renders a JSON log.
 *
 * <p>The driver is never built against scala-compiler. It loads the consumer toolchain's own
 * compiler jars in an isolated class loader and talks to the compiler by reflection, so it follows
 * whichever version the consumer uses: {@code Global} and {@code StoreReporter} for Scala 2.13, or
 * dotc's {@code Driver} for Scala 3 (see {@link Scala3Frontend}).
 */
public final class ScalacCheck {

  /**
   * Code of the error reported when {@code -Werror} turned warnings into a failure. scalac reports
   * that error without a position or a name, and the runner's parser looks for this exact code.
   */
  /* default */ static final String WERROR_CODE = "scalac.warnings.as.errors";

  /**
   * Code of the rules_scala dependency analyzer warning about a direct dependency the sources never
   * use. The runner's parser looks for this exact code.
   */
  /* default */ static final String UNUSED_DEP_CODE = "scalac.unused.dep";

  /**
   * Code of the rules_scala dependency analyzer warning about a dependency the sources use but the
   * rule does not list. The runner's parser looks for this exact code.
   */
  /* default */ static final String MISSING_DEP_CODE = "scalac.missing.dep";

  /** Code of every scalac diagnostic: Scala 2 has no diagnostic ids. */
  /* default */ static final String GENERIC_CODE = "scalac";

  /** The analyzer option. */
  private static final String ANALYZER_OPTION = "-P:dependency-analyzer:";

  /** The wartremover option. */
  private static final String WART_OPTION = "-P:wartremover:traverser:";

  /** The stack bytes. */
  private static final long STACK_BYTES = 64L * 1024 * 1024;

  private ScalacCheck() {}

  /**
   * Checks the request and returns the JSON log.
   *
   * <p>Each request line is {@code key=value}. Keys are {@code source} (.scala, or .java only to
   * resolve symbols), {@code srcjar}, {@code classpath}, {@code compiler} (the toolchain's compiler
   * jars), {@code plugin}, {@code analyzer} (the dependency analyzer plugin jars), {@code warts} (a
   * config file of wartremover wart names), {@code direct} (a direct dep jar and its dep label,
   * split by a tab) and {@code scalacopt}; they may repeat.
   */
  public static String check(final List<String> request) throws IOException {
    final List<String> sources = new ArrayList<>();
    final List<String> srcjars = new ArrayList<>();
    final List<String> classpath = new ArrayList<>();
    final List<String> compiler = new ArrayList<>();
    final List<String> plugins = new ArrayList<>();
    final List<String> analyzer = new ArrayList<>();
    final List<String> direct = new ArrayList<>();
    final List<String> options = new ArrayList<>();
    final List<String> warts = new ArrayList<>();
    for (final String line : request) {
      if (line.isEmpty()) {
        continue;
      }
      final int split = line.indexOf('=');
      if (split < 0) {
        throw new IOException("malformed request line: " + line);
      }
      final String value = line.substring(split + 1);
      switch (line.substring(0, split)) {
        case "source":
          sources.add(value);
          break;
        case "srcjar":
          srcjars.add(value);
          break;
        case "classpath":
          classpath.add(value);
          break;
        case "compiler":
          compiler.add(value);
          break;
        case "plugin":
          plugins.add(value);
          break;
        case "analyzer":
          analyzer.add(value);
          break;
        case "direct":
          direct.add(value);
          break;
        case "warts":
          warts.addAll(wartNames(Path.of(value)));
          break;
        case "scalacopt":
          options.add(value);
          break;
        default:
          throw new IOException("unknown request key: " + line.substring(0, split));
      }
    }
    if (compiler.isEmpty()) {
      throw new IOException("request has no compiler= jars");
    }
    final Path work = Files.createTempDirectory("scalac_check");
    try {
      final Path classes = Files.createDirectory(work.resolve("classes"));
      final List<String> inputs = new ArrayList<>(sources);
      final Map<String, String> names = new LinkedHashMap<>();
      int index = 0;
      for (final String srcjar : srcjars) {
        final Path extracted = Files.createDirectory(work.resolve("srcjar" + index));
        index++;
        inputs.addAll(Diagnostics.extract(srcjar, extracted, names, ".scala", ".java"));
      }
      final List<String> args = new ArrayList<>(options);
      args.addAll(List.of("-d", classes.toString()));
      args.addAll(List.of("-classpath", String.join(File.pathSeparator, classpath)));
      for (final String plugin : plugins) {
        args.add("-Xplugin:" + plugin);
      }
      if (!analyzer.isEmpty()) {
        // One entry: the plugin loads the rules_scala reporter class from its own jars.
        args.add("-Xplugin:" + String.join(File.pathSeparator, analyzer));
        args.addAll(directOptions(direct));
      } else if (!direct.isEmpty()) {
        throw new IOException("request has direct= lines but no analyzer= jars");
      }
      for (final String wart : warts) {
        args.add(WART_OPTION + "org.wartremover.warts." + wart);
      }
      if (!warts.isEmpty()) {
        // A name that does not load as a wart must fail the check, not drop out silently.
        args.add("-P:wartremover:on-wart-load-error:failure");
      }
      final List<Entry> entries = new ArrayList<>();
      final int exit = runOnBigStack(compiler, args, inputs, entries, names);
      Diagnostics.sort(entries);
      return Diagnostics.render("scalac", exit, entries);
    } finally {
      Diagnostics.delete(work);
    }
  }

  /** The wart names in a config file: one per line. */
  /* default */ static List<String> wartNames(final Path file) throws IOException {
    final List<String> names = new ArrayList<>();
    for (final String line : Files.readAllLines(file)) {
      final String name = line.strip();
      if (!name.isEmpty()) {
        names.add(name);
      }
    }
    return names;
  }

  /**
   * The analyzer's direct-jars and direct-targets options from the {@code direct} request values.
   *
   * <p>Each value is a jar and a label split by the last tab; labels never hold a tab. Both are
   * already escaped for the plugin's {@code ;} lists, and the two lists stay aligned by index.
   */
  /* default */ static List<String> directOptions(final List<String> direct) throws IOException {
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

  /** scalac recurses deeply, so it runs on a thread with a large stack. */
  private static int runOnBigStack(
      final List<String> compilerJars,
      final List<String> args,
      final List<String> inputs,
      final List<Entry> entries,
      final Map<String, String> names)
      throws IOException {
    final Object[] outcome = new Object[2];
    final Thread thread =
        new Thread(
            null,
            () -> {
              try {
                outcome[0] = run(compilerJars, args, inputs, entries, names);
              } catch (IOException | RuntimeException | StackOverflowError err) {
                outcome[1] = err;
              }
            },
            "scalac_check",
            STACK_BYTES);
    thread.start();
    try {
      thread.join();
    } catch (InterruptedException err) {
      Thread.currentThread().interrupt();
      throw new IOException("interrupted", err);
    }
    if (outcome[1] instanceof IOException) {
      throw (IOException) outcome[1];
    }
    if (outcome[1] != null) {
      throw new IOException("scalac_check failed: " + outcome[1], (Throwable) outcome[1]);
    }
    return (Integer) outcome[0];
  }

  private static int run(
      final List<String> compilerJars,
      final List<String> args,
      final List<String> inputs,
      final List<Entry> entries,
      final Map<String, String> names)
      throws IOException {
    final Thread thread = Thread.currentThread();
    final ClassLoader previous = thread.getContextClassLoader();
    final ClassLoader loader = CompilerLoader.get(compilerJars);
    try {
      thread.setContextClassLoader(loader);
      if (Scala3Frontend.present(loader)) {
        Scala3Frontend.compile(loader, args, inputs, entries, names);
        return settle(entries);
      }
      final Class<?> settingsClass = loader.loadClass("scala.tools.nsc.Settings");
      final Class<?> reporterClass = loader.loadClass("scala.tools.nsc.reporters.Reporter");
      final Class<?> storeClass = loader.loadClass("scala.tools.nsc.reporters.StoreReporter");
      final Class<?> globalClass = loader.loadClass("scala.tools.nsc.Global");
      final Class<?> runClass = loader.loadClass("scala.tools.nsc.Global$Run");
      final Class<?> onceClass = loader.loadClass("scala.collection.IterableOnce");
      final Class<?> listClass = loader.loadClass("scala.collection.immutable.List$");
      final Class<?> converters = loader.loadClass("scala.jdk.javaapi.CollectionConverters");
      final Object listModule = listClass.getField("MODULE$").get(null);
      final Method from = listClass.getMethod("from", onceClass);
      final Method asScala = converters.getMethod("asScala", Iterable.class);

      final Object settings = settingsClass.getConstructor().newInstance();
      final Object parsed =
          settingsClass
              .getMethod("processArguments", from.getReturnType(), boolean.class)
              .invoke(settings, from.invoke(listModule, asScala.invoke(null, args)), true);
      final Object result = parsed.getClass().getMethod("_1").invoke(parsed);
      if (!Boolean.TRUE.equals(result)) {
        throw new IOException("scalac rejected its options: " + args);
      }
      final Object reporter = storeClass.getConstructor(settingsClass).newInstance(settings);
      final Object global =
          globalClass.getConstructor(settingsClass, reporterClass).newInstance(settings, reporter);
      final Object compileRun = runClass.getConstructor(globalClass).newInstance(global);
      runClass
          .getMethod("compile", from.getReturnType())
          .invoke(compileRun, from.invoke(listModule, asScala.invoke(null, inputs)));
      reporterClass.getMethod("finish").invoke(reporter);
      collect(storeClass.getMethod("infos").invoke(reporter), entries, names);
      return settle(entries);
    } catch (InvocationTargetException err) {
      throw new IOException("scalac failed: " + err.getCause(), err.getCause());
    } catch (ReflectiveOperationException err) {
      throw new IOException("the compiler jars do not look like scalac 2.13 or dotc: " + err, err);
    } finally {
      thread.setContextClassLoader(previous);
    }
  }

  /**
   * Returns the exit code for the collected entries. Unused and missing dependency warnings have no
   * position, so when they are the only warnings, the warnings-as-errors failure they caused is
   * dropped.
   */
  /* default */ static int settle(final List<Entry> entries) {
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

  private static void collect(
      final Object infos, final List<Entry> entries, final Map<String, String> names)
      throws ReflectiveOperationException {
    final Object iterator = infos.getClass().getMethod("iterator").invoke(infos);
    final Method hasNextMethod = iterator.getClass().getMethod("hasNext");
    final Method next = iterator.getClass().getMethod("next");
    while ((Boolean) hasNextMethod.invoke(iterator)) {
      record(next.invoke(iterator), entries, names);
    }
  }

  private static void record(
      final Object info, final List<Entry> entries, final Map<String, String> names)
      throws ReflectiveOperationException {
    final Class<?> type = info.getClass();
    final String severity;
    switch (String.valueOf(type.getMethod("severity").invoke(info))) {
      case "ERROR":
        severity = "error";
        break;
      case "WARNING":
        severity = "warning";
        break;
      case "INFO":
        severity = "note";
        break;
      default:
        return;
    }
    final String message = String.valueOf(type.getMethod("msg").invoke(info));
    String file = "";
    long line = 0;
    long column = 0;
    final Object pos = type.getMethod("pos").invoke(info);
    if ((Boolean) pos.getClass().getMethod("isDefined").invoke(pos)) {
      final Object source = pos.getClass().getMethod("source").invoke(pos);
      final String path = String.valueOf(source.getClass().getMethod("path").invoke(source));
      final int lineNumber = ((Number) pos.getClass().getMethod("line").invoke(pos)).intValue();
      final int point = ((Number) pos.getClass().getMethod("point").invoke(pos)).intValue();
      // Scalac's own column expands tabs; count UTF-16 units from the start of the line instead.
      final int start =
          ((Number)
                  source
                      .getClass()
                      .getMethod("lineToOffset", int.class)
                      .invoke(source, lineNumber - 1))
              .intValue();
      if (lineNumber > 0 && point >= start) {
        file = names.getOrDefault(path, relative(path));
        line = lineNumber;
        column = point - start + 1;
      }
    }
    final String code = codeOf(severity, file, message);
    entries.add(new Entry(file, line, column, severity, code, Diagnostics.stable(message, names)));
  }

  /** The code of a scalac diagnostic: the analyzer and -Werror messages have their own. */
  /* default */ static String codeOf(
      final String severity, final String file, final String message) {
    if (Objects.equals(severity, "error") && file.isEmpty() && message.contains("-Werror")) {
      return WERROR_CODE;
    }
    final boolean target = Objects.equals(severity, "warning") && message.startsWith("Target '");
    if (target && file.isEmpty() && message.contains("is specified as a dependency to")) {
      return UNUSED_DEP_CODE;
    }
    // The analyzer reports a missing dependency at the line that uses it.
    if (target && message.contains("is used but isn't explicitly declared")) {
      return MISSING_DEP_CODE;
    }
    return GENERIC_CODE;
  }

  /**
   * scalac reports the paths it was given; the runner matches the working-directory-relative ones.
   */
  /* default */ static String relative(final String path) {
    final String cwd = Path.of("").toAbsolutePath().toString() + File.separator;
    return path.startsWith(cwd) ? path.substring(cwd.length()) : path;
  }
}
