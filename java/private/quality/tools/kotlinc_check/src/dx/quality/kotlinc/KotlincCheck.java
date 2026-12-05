package dx.quality.kotlinc;

import dx.quality.worker.CompilerLoader;
import dx.quality.worker.Diagnostics;
import dx.quality.worker.Diagnostics.Entry;
import java.io.File;
import java.io.IOException;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.InvalidPathException;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * Runs kotlinc on a target's sources without keeping classes and renders a JSON log.
 *
 * <p>The driver is never built against kotlin-compiler. It loads the consumer toolchain's own
 * compiler jars in an isolated class loader and talks to {@code K2JVMCompiler} and {@code
 * MessageCollector} by reflection, so it follows whichever kotlinc version the consumer uses.
 */
public final class KotlincCheck {

  /**
   * Code of the error reported when {@code -Werror} turned warnings into a failure. kotlinc reports
   * that error without a position or a name, and the runner's parser looks for this exact code.
   */
  /* default */ static final String WERROR_CODE = "kotlinc.warnings.as.errors";

  /** Code of a diagnostic kotlinc gave no internal name. */
  /* default */ static final String GENERIC_CODE = "kotlinc";

  /** The named. */
  private static final Pattern NAMED =
      Pattern.compile("^\\[([A-Z][A-Z0-9_]*)\\] (.*)$", Pattern.DOTALL);

  /** The request keys {@link #check} accepts. */
  private static final Set<String> KEYS =
      Set.of(
          "source",
          "srcjar",
          "classpath",
          "compiler",
          "plugin",
          "pluginopt",
          "friend",
          "kotlincopt",
          "module");

  private KotlincCheck() {}

  /**
   * Checks the request and returns the JSON log.
   *
   * <p>Each request line is {@code key=value}. Keys are {@code source} (.kt, .kts or .java, the
   * latter only to resolve symbols), {@code srcjar}, {@code classpath}, {@code compiler} (the
   * toolchain's compiler jars), {@code plugin}, {@code pluginopt}, {@code friend}, {@code
   * kotlincopt} and {@code module}; they may repeat.
   */
  public static String check(final List<String> request) throws IOException {
    final Map<String, List<String>> values = Diagnostics.parseRequest(request, KEYS);
    final List<String> sources = values.getOrDefault("source", List.of());
    final List<String> classpath = values.getOrDefault("classpath", List.of());
    final List<String> compiler = values.getOrDefault("compiler", List.of());
    final List<String> plugins = values.getOrDefault("plugin", List.of());
    final List<String> pluginOptions = values.getOrDefault("pluginopt", List.of());
    final List<String> friends = values.getOrDefault("friend", List.of());
    final List<String> options = values.getOrDefault("kotlincopt", List.of());
    final List<String> modules = values.getOrDefault("module", List.of());
    final String module = modules.isEmpty() ? null : modules.get(modules.size() - 1);
    if (compiler.isEmpty()) {
      throw new IOException("request has no compiler= jars");
    }
    final Path work = Files.createTempDirectory("kotlinc_check");
    try {
      final Path classes = Files.createDirectory(work.resolve("classes"));
      final Map<String, String> names = new LinkedHashMap<>();
      final List<String> inputs = new ArrayList<>(sources);
      inputs.addAll(
          Diagnostics.extractAll(
              values.getOrDefault("srcjar", List.of()), work, names, ".kt", ".kts", ".java"));
      final List<String> args = new ArrayList<>(options);
      args.addAll(List.of("-no-stdlib", "-no-reflect", "-d", classes.toString()));
      args.add("-Xrender-internal-diagnostic-names");
      if (module != null) {
        args.addAll(List.of("-module-name", module));
      }
      if (!classpath.isEmpty()) {
        args.addAll(List.of("-classpath", String.join(File.pathSeparator, classpath)));
      }
      if (!friends.isEmpty()) {
        args.add("-Xfriend-paths=" + String.join(",", friends));
      }
      for (final String plugin : plugins) {
        args.add("-Xplugin=" + plugin);
      }
      for (final String option : pluginOptions) {
        args.addAll(List.of("-P", option));
      }
      args.addAll(inputs);
      final List<Entry> entries = new ArrayList<>();
      final int exit = run(compiler, args, entries, names);
      Diagnostics.sort(entries);
      return Diagnostics.render("kotlinc", exit, entries);
    } finally {
      Diagnostics.delete(work);
    }
  }

  private static int run(
      final List<String> compilerJars,
      final List<String> args,
      final List<Entry> entries,
      final Map<String, String> names)
      throws IOException {
    final Thread thread = Thread.currentThread();
    final ClassLoader previous = thread.getContextClassLoader();
    final ClassLoader loader = CompilerLoader.get(compilerJars);
    try {
      thread.setContextClassLoader(loader);
      System.setProperty("idea.io.use.nio2", "true");
      System.setProperty("java.awt.headless", "true");
      final Class<?> compilerClass = loader.loadClass("org.jetbrains.kotlin.cli.jvm.K2JVMCompiler");
      final Class<?> argumentsClass =
          loader.loadClass("org.jetbrains.kotlin.cli.common.arguments.K2JVMCompilerArguments");
      final Class<?> cliCompiler = loader.loadClass("org.jetbrains.kotlin.cli.common.CLICompiler");
      final Class<?> collectorClass =
          loader.loadClass("org.jetbrains.kotlin.cli.common.messages.MessageCollector");
      final Class<?> servicesClass = loader.loadClass("org.jetbrains.kotlin.config.Services");
      final Class<?> commonArguments =
          loader.loadClass("org.jetbrains.kotlin.cli.common.arguments.CommonCompilerArguments");
      final Object compiler = compilerClass.getDeclaredConstructor().newInstance();
      final Object arguments = argumentsClass.getDeclaredConstructor().newInstance();
      cliCompiler
          .getMethod("parseArguments", String[].class, commonArguments)
          .invoke(compiler, args.toArray(new String[0]), arguments);
      final Object collector =
          Proxy.newProxyInstance(
              loader, new Class<?>[] {collectorClass}, new Collector(entries, names));
      final Object services = servicesClass.getField("EMPTY").get(null);
      final Object result =
          cliCompiler
              .getMethod("exec", collectorClass, servicesClass, commonArguments)
              .invoke(compiler, collector, services, arguments);
      final String code = String.valueOf(result);
      if (Objects.equals(code, "OK")) {
        return 0;
      }
      if (Objects.equals(code, "COMPILATION_ERROR")) {
        return 1;
      }
      throw new IOException("kotlinc ended with " + code + ": " + describe(entries));
    } catch (InvocationTargetException err) {
      throw new IOException("kotlinc failed: " + err.getCause(), err.getCause());
    } catch (ReflectiveOperationException err) {
      throw new IOException("the compiler jars do not look like kotlinc: " + err, err);
    } finally {
      thread.setContextClassLoader(previous);
    }
  }

  private static String describe(final List<Entry> entries) {
    final StringBuilder out = new StringBuilder();
    for (final Entry e : entries) {
      out.append(e.severity()).append(' ').append(e.message()).append('\n');
    }
    return out.toString();
  }

  /** The severity of a kotlinc message kind, or null when the kind is not a diagnostic. */
  private static String severityOf(final String kind) {
    switch (kind) {
      case "ERROR":
      case "EXCEPTION":
        return "error";
      case "WARNING":
      case "STRONG_WARNING":
        return "warning";
      case "INFO":
        return "note";
      default:
        return null; // LOGGING and OUTPUT are not diagnostics.
    }
  }

  /** A diagnostic position: the file, and the 1-based line and column, or none. */
  private record Position(String file, long line, long column) {}

  /** The reflective {@code MessageCollector} that records every diagnostic. */
  private static final class Collector implements InvocationHandler {
    /** The entries. */
    private final List<Entry> entries;

    /** The names. */
    private final Map<String, String> names;

    /** The errors. */
    private boolean errors;

    /* default */ Collector(final List<Entry> entries, final Map<String, String> names) {
      this.entries = entries;
      this.names = names;
    }

    // A proxy's equals is identity: the proxy equals only itself.
    @SuppressWarnings({"ReferenceEquality", "PMD.CompareObjectsWithEquals"})
    @Override
    public Object invoke(final Object proxy, final Method method, final Object[] args)
        throws Throwable {
      switch (method.getName()) {
        case "report":
          record(args);
          return null;
        case "hasErrors":
          return errors;
        case "clear":
          return null;
        case "hashCode":
          return System.identityHashCode(proxy);
        case "equals":
          return proxy == args[0];
        case "toString":
          return "KotlincCheck.Collector";
        default:
          throw new UnsupportedOperationException(method.toString());
      }
    }

    private void record(final Object... args) throws ReflectiveOperationException {
      final String severity = severityOf(String.valueOf(args[0]));
      if (severity == null) {
        return;
      }
      if (Objects.equals(severity, "error")) {
        errors = true;
      }
      String message = String.valueOf(args[1]);
      final Position where = position(args[2]);
      String code = GENERIC_CODE;
      final Matcher named = NAMED.matcher(message);
      if (named.matches()) {
        code = named.group(1);
        message = named.group(2);
      } else if (Objects.equals(severity, "error")
          && where.file().isEmpty()
          && message.contains("-Werror")) {
        code = WERROR_CODE;
      }
      entries.add(
          new Entry(
              where.file(),
              where.line(),
              where.column(),
              severity,
              code,
              Diagnostics.stable(message, names)));
    }

    private Position position(final Object location) throws ReflectiveOperationException {
      if (location == null) {
        return new Position("", 0, 0);
      }
      final Class<?> type = location.getClass();
      final String path = (String) type.getMethod("getPath").invoke(location);
      final long lineNumber = ((Number) type.getMethod("getLine").invoke(location)).longValue();
      final long columnNumber =
          ((Number) type.getMethod("getColumn").invoke(location)).longValue();
      if (path == null || lineNumber <= 0 || columnNumber <= 0) {
        return new Position("", 0, 0);
      }
      return new Position(names.getOrDefault(path, relative(path)), lineNumber, columnNumber);
    }
  }

  /** kotlinc reports absolute paths; the runner matches the working-directory-relative ones. */
  private static String relative(final String path) {
    final Path cwd = Path.of("").toAbsolutePath();
    final Path absolute;
    try {
      absolute = Path.of(path);
    } catch (InvalidPathException e) {
      return path;
    }
    return absolute.isAbsolute() && absolute.startsWith(cwd)
        ? cwd.relativize(absolute).toString()
        : path;
  }
}
