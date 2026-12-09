package dx.quality.scalac;

import dx.quality.worker.Diagnostics;
import dx.quality.worker.Diagnostics.Entry;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Optional;
import java.util.regex.Pattern;

/**
 * Runs dotc, the Scala 3 compiler, through its documented {@code Driver.process} entry point.
 *
 * <p>Nothing is compiled against dotty: diagnostics arrive in a {@link Proxy} of the stable {@code
 * dotty.tools.dotc.interfaces} types, and every call goes through those interface methods.
 */
final class Scala3Frontend {
  /** The dotc level of an error. */
  private static final int ERROR = 2;

  /** The dotc level of a warning. */
  private static final int WARNING = 1;

  /** The "1 warning found" lines dotc prints at the end of a run. */
  private static final Pattern SUMMARY = Pattern.compile("\\d+ (warnings?|errors?) found");

  private Scala3Frontend() {}

  /** Whether the compiler jars hold dotc. */
  /* default */ static boolean present(final ClassLoader loader) {
    return loader.getResource("dotty/tools/dotc/Driver.class") != null;
  }

  /** Compiles the inputs and adds every diagnostic to {@code entries}. */
  /* default */ static void compile(
      final ClassLoader loader,
      final List<String> options,
      final List<String> inputs,
      final List<Entry> entries,
      final Map<String, String> names)
      throws ReflectiveOperationException {
    final Class<?> reporterType = loader.loadClass("dotty.tools.dotc.interfaces.SimpleReporter");
    final Class<?> callbackType = loader.loadClass("dotty.tools.dotc.interfaces.CompilerCallback");
    final Methods methods = Methods.load(loader);
    final InvocationHandler handler =
        (proxy, method, args) -> {
          if (Objects.equals(method.getName(), "report")) {
            try {
              final Entry found = entry(args[0], methods, names);
              if (!SUMMARY.matcher(found.message()).matches()) {
                entries.add(found);
              }
            } catch (InvocationTargetException err) {
              throw err.getCause();
            }
          }
          return null;
        };
    final Object reporter = Proxy.newProxyInstance(loader, new Class<?>[] {reporterType}, handler);
    final List<String> all = new ArrayList<>(options);
    all.addAll(inputs);
    final Class<?> driver = loader.loadClass("dotty.tools.dotc.Driver");
    driver
        .getMethod("process", String[].class, reporterType, callbackType)
        .invoke(driver.getConstructor().newInstance(), all.toArray(new String[0]), reporter, null);
  }

  private static Entry entry(
      final Object diagnostic, final Methods methods, final Map<String, String> names)
      throws ReflectiveOperationException {
    final String severity = severityOf(((Number) methods.level().invoke(diagnostic)).intValue());
    final String text = String.valueOf(methods.message().invoke(diagnostic));
    final Optional<?> pos = (Optional<?>) methods.position().invoke(diagnostic);
    final Place place = pos.isPresent() ? locate(pos.get(), methods, names) : new Place("", 0, 0);
    String code = ScalacCheck.GENERIC_CODE;
    if (Objects.equals(severity, "error") && place.file().isEmpty() && text.contains("-Werror")) {
      code = ScalacCheck.WERROR_CODE;
    }
    return new Entry(
        place.file(),
        place.line(),
        place.column(),
        severity,
        code,
        Diagnostics.stable(text, names));
  }

  private static String severityOf(final int level) {
    return switch (level) {
      case ERROR -> "error";
      case WARNING -> "warning";
      default -> "note";
    };
  }

  private static Place locate(
      final Object location, final Methods methods, final Map<String, String> names)
      throws ReflectiveOperationException {
    final Object src = methods.source().invoke(location);
    final String name = String.valueOf(methods.path().invoke(src));
    final char[] chars = (char[]) methods.content().invoke(src);
    final int offset = ((Number) methods.point().invoke(location)).intValue();
    if (offset < 0 || offset > chars.length) {
      return new Place("", 0, 0);
    }
    int start = offset;
    while (start > 0 && chars[start - 1] != '\n') {
      start--;
    }
    return new Place(
        names.getOrDefault(name, ScalacCheck.relative(name)),
        ((Number) methods.line().invoke(location)).longValue() + 1,
        (long) offset - start + 1);
  }

  /** Where a diagnostic points; the empty file means nowhere. */
  private record Place(String file, long line, long column) {}

  /** The dotc interface methods the diagnostics are read through. */
  private record Methods(
      Method level,
      Method message,
      Method position,
      Method line,
      Method point,
      Method source,
      Method path,
      Method content) {
    /* default */ static Methods load(final ClassLoader loader)
        throws ReflectiveOperationException {
      final Class<?> diagnosticType = loader.loadClass("dotty.tools.dotc.interfaces.Diagnostic");
      final Class<?> positionType = loader.loadClass("dotty.tools.dotc.interfaces.SourcePosition");
      final Class<?> sourceType = loader.loadClass("dotty.tools.dotc.interfaces.SourceFile");
      return new Methods(
          diagnosticType.getMethod("level"),
          diagnosticType.getMethod("message"),
          diagnosticType.getMethod("position"),
          positionType.getMethod("line"),
          positionType.getMethod("point"),
          positionType.getMethod("source"),
          sourceType.getMethod("path"),
          sourceType.getMethod("content"));
    }
  }
}
