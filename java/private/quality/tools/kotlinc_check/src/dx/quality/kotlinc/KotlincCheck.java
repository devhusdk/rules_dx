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
    final List<String> sources = new ArrayList<>();
    final List<String> srcjars = new ArrayList<>();
    final List<String> classpath = new ArrayList<>();
    final List<String> compiler = new ArrayList<>();
    final List<String> plugins = new ArrayList<>();
    final List<String> pluginOptions = new ArrayList<>();
    final List<String> friends = new ArrayList<>();
    final List<String> options = new ArrayList<>();
    String module = null;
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
        case "pluginopt":
          pluginOptions.add(value);
          break;
        case "friend":
          friends.add(value);
          break;
        case "kotlincopt":
          options.add(value);
          break;
        case "module":
          module = value;
          break;
        default:
          throw new IOException("unknown request key: " + line.substring(0, split));
      }
    }
    if (compiler.isEmpty()) {
      throw new IOException("request has no compiler= jars");
    }
    final Path work = Files.createTempDirectory("kotlinc_check");
    try {
      final Path classes = Files.createDirectory(work.resolve("classes"));
      final List<String> inputs = new ArrayList<>(sources);
      final Map<String, String> names = new LinkedHashMap<>();
      int index = 0;
      for (final String srcjar : srcjars) {
        final Path extracted = Files.createDirectory(work.resolve("srcjar" + index));
        index++;
        inputs.addAll(Diagnostics.extract(srcjar, extracted, names, ".kt", ".kts", ".java"));
      }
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
      final String kind = String.valueOf(args[0]);
      final String severity;
      switch (kind) {
        case "ERROR":
        case "EXCEPTION":
          severity = "error";
          break;
        case "WARNING":
        case "STRONG_WARNING":
          severity = "warning";
          break;
        case "INFO":
          severity = "note";
          break;
        default:
          return; // LOGGING and OUTPUT are not diagnostics.
      }
      if (Objects.equals(severity, "error")) {
        errors = true;
      }
      String message = String.valueOf(args[1]);
      String file = "";
      long line = 0;
      long column = 0;
      final Object location = args[2];
      if (location != null) {
        final Class<?> type = location.getClass();
        final String path = (String) type.getMethod("getPath").invoke(location);
        final long lineNumber = ((Number) type.getMethod("getLine").invoke(location)).longValue();
        final long columnNumber =
            ((Number) type.getMethod("getColumn").invoke(location)).longValue();
        if (path != null && lineNumber > 0 && columnNumber > 0) {
          file = names.getOrDefault(path, relative(path));
          line = lineNumber;
          column = columnNumber;
        }
      }
      String code = GENERIC_CODE;
      final Matcher named = NAMED.matcher(message);
      if (named.matches()) {
        code = named.group(1);
        message = named.group(2);
      } else if (Objects.equals(severity, "error")
          && file.isEmpty()
          && message.contains("-Werror")) {
        code = WERROR_CODE;
      }
      entries.add(
          new Entry(file, line, column, severity, code, Diagnostics.stable(message, names)));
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
