package dx.quality.kotlinc;

import dx.quality.worker.CompilerLoader;
import dx.quality.worker.Diagnostics;
import dx.quality.worker.Diagnostics.Entry;
import dx.quality.worker.Request;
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
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.concurrent.ConcurrentHashMap;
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

  /** The request keys a kotlinc check accepts. */
  private static final String[] KEYS = {
    "source",
    "srcjar",
    "classpath",
    "compiler",
    "plugin",
    "pluginopt",
    "friend",
    "kotlincopt",
    "module"
  };

  private KotlincCheck() {}

  /** Checks the request and returns the JSON log. */
  public static String check(final List<String> request) throws IOException {
    final Request parsed = Request.parse(request, KEYS);
    final List<String> compiler = parsed.all("compiler");
    if (compiler.isEmpty()) {
      throw new IOException("request has no compiler= jars");
    }
    final Path work = Files.createTempDirectory("kotlinc_check");
    try {
      final Map<String, String> names = new ConcurrentHashMap<>();
      final List<String> args = arguments(parsed, work, names);
      final List<Entry> entries = new ArrayList<>();
      final int exit = run(compiler, args, entries, names);
      Diagnostics.sort(entries);
      return Diagnostics.render("kotlinc", exit, entries);
    } finally {
      Diagnostics.delete(work);
    }
  }

  /** The kotlinc command line: its options and the sources, with srcjars extracted under work. */
  private static List<String> arguments(
      final Request request, final Path work, final Map<String, String> names) throws IOException {
    final Path classes = Files.createDirectory(work.resolve("classes"));
    final List<String> inputs = new ArrayList<>(request.all("source"));
    int index = 0;
    for (final String srcjar : request.all("srcjar")) {
      final Path extracted = Files.createDirectory(work.resolve("srcjar" + index));
      index++;
      inputs.addAll(Diagnostics.extract(srcjar, extracted, names, ".kt", ".kts", ".java"));
    }
    final List<String> args = new ArrayList<>(request.all("kotlincopt"));
    args.addAll(List.of("-no-stdlib", "-no-reflect", "-d", classes.toString()));
    args.add("-Xrender-internal-diagnostic-names");
    final String module = request.last("module");
    if (module != null) {
      args.addAll(List.of("-module-name", module));
    }
    final List<String> classpath = request.all("classpath");
    if (!classpath.isEmpty()) {
      args.addAll(List.of("-classpath", String.join(File.pathSeparator, classpath)));
    }
    final List<String> friends = request.all("friend");
    if (!friends.isEmpty()) {
      args.add("-Xfriend-paths=" + String.join(",", friends));
    }
    for (final String plugin : request.all("plugin")) {
      args.add("-Xplugin=" + plugin);
    }
    for (final String option : request.all("pluginopt")) {
      args.addAll(List.of("-P", option));
    }
    args.addAll(inputs);
    return args;
  }

  private static int run(
      final List<String> compilerJars,
      final List<String> args,
      final List<Entry> entries,
      final Map<String, String> names)
      throws IOException {
    try {
      return CompilerLoader.within(compilerJars, loader -> exec(loader, args, entries, names));
    } catch (InvocationTargetException err) {
      throw new IOException("kotlinc failed: " + err.getCause(), err.getCause());
    } catch (ReflectiveOperationException err) {
      throw new IOException("the compiler jars do not look like kotlinc: " + err, err);
    }
  }

  private static int exec(
      final ClassLoader loader,
      final List<String> args,
      final List<Entry> entries,
      final Map<String, String> names)
      throws IOException, ReflectiveOperationException {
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
    final Object proxy =
        Proxy.newProxyInstance(
            loader, new Class<?>[] {collectorClass}, new Collector(entries, names));
    final Object services = servicesClass.getField("EMPTY").get(null);
    final Object result =
        cliCompiler
            .getMethod("exec", collectorClass, servicesClass, commonArguments)
            .invoke(compiler, proxy, services, arguments);
    final String code = String.valueOf(result);
    if (Objects.equals(code, "OK")) {
      return 0;
    }
    if (Objects.equals(code, "COMPILATION_ERROR")) {
      return 1;
    }
    throw new IOException("kotlinc ended with " + code + ": " + describe(entries));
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

    @Override
    public Object invoke(final Object proxy, final Method method, final Object[] args)
        throws Throwable {
      return switch (method.getName()) {
        case "report" -> {
          record(args);
          yield null;
        }
        case "hasErrors" -> errors;
        case "clear" -> null;
        case "hashCode" -> System.identityHashCode(proxy);
        case "equals" ->
            args[0] != null
                && Proxy.isProxyClass(args[0].getClass())
                && equals(Proxy.getInvocationHandler(args[0]));
        case "toString" -> "KotlincCheck.Collector";
        default -> throw new UnsupportedOperationException(method.toString());
      };
    }

    private void record(final Object... args) throws ReflectiveOperationException {
      final String severity = severityOf(String.valueOf(args[0]));
      if (severity == null) {
        return;
      }
      final boolean error = Objects.equals(severity, "error");
      if (error) {
        errors = true;
      }
      final Position where = locate(args[2]);
      final String raw = String.valueOf(args[1]);
      final Matcher named = NAMED.matcher(raw);
      final String message = named.matches() ? named.group(2) : raw;
      String code = GENERIC_CODE;
      if (named.matches()) {
        code = named.group(1);
      } else if (error && where.file().isEmpty() && message.contains("-Werror")) {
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

    private static String severityOf(final String kind) {
      return switch (kind) {
        case "ERROR", "EXCEPTION" -> "error";
        case "WARNING", "STRONG_WARNING" -> "warning";
        case "INFO" -> "note";
        default -> null;
      };
    }

    private Position locate(final Object location) throws ReflectiveOperationException {
      if (location == null) {
        return new Position("", 0, 0);
      }
      final Class<?> type = location.getClass();
      final String path = (String) type.getMethod("getPath").invoke(location);
      final long line = ((Number) type.getMethod("getLine").invoke(location)).longValue();
      final long column = ((Number) type.getMethod("getColumn").invoke(location)).longValue();
      if (path == null || line <= 0 || column <= 0) {
        return new Position("", 0, 0);
      }
      return new Position(names.getOrDefault(path, relative(path)), line, column);
    }
  }

  /** Where a diagnostic points; the empty file means nowhere. */
  private record Position(String file, long line, long column) {}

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
