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
  /** The error. */
  private static final int ERROR = 2;

  /** The warning. */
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
    final Class<?> diagnosticType = loader.loadClass("dotty.tools.dotc.interfaces.Diagnostic");
    final Class<?> positionType = loader.loadClass("dotty.tools.dotc.interfaces.SourcePosition");
    final Class<?> sourceType = loader.loadClass("dotty.tools.dotc.interfaces.SourceFile");
    final Method level = diagnosticType.getMethod("level");
    final Method message = diagnosticType.getMethod("message");
    final Method position = diagnosticType.getMethod("position");
    final Method line = positionType.getMethod("line");
    final Method point = positionType.getMethod("point");
    final Method source = positionType.getMethod("source");
    final Method path = sourceType.getMethod("path");
    final Method content = sourceType.getMethod("content");

    final InvocationHandler handler =
        (proxy, method, args) -> {
          if (Objects.equals(method.getName(), "report")) {
            final Object diagnostic = args[0];
            try {
              final Entry found =
                  entry(
                      diagnostic,
                      level,
                      message,
                      position,
                      line,
                      point,
                      source,
                      path,
                      content,
                      names);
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
      final Object diagnostic,
      final Method level,
      final Method message,
      final Method position,
      final Method line,
      final Method point,
      final Method source,
      final Method path,
      final Method content,
      final Map<String, String> names)
      throws ReflectiveOperationException {
    final int levelValue = ((Number) level.invoke(diagnostic)).intValue();
    final String severity =
        levelValue == ERROR ? "error" : levelValue == WARNING ? "warning" : "note";
    final String text = String.valueOf(message.invoke(diagnostic));
    String file = "";
    long lineNumber = 0;
    long column = 0;
    final Optional<?> pos = (Optional<?>) position.invoke(diagnostic);
    if (pos.isPresent()) {
      final Object location = pos.get();
      final Object src = source.invoke(location);
      final String name = String.valueOf(path.invoke(src));
      final char[] chars = (char[]) content.invoke(src);
      final int offset = ((Number) point.invoke(location)).intValue();
      if (offset >= 0 && offset <= chars.length) {
        int start = offset;
        while (start > 0 && chars[start - 1] != '\n') {
          start--;
        }
        file = names.getOrDefault(name, ScalacCheck.relative(name));
        lineNumber = ((Number) line.invoke(location)).longValue() + 1;
        column = (long) offset - start + 1;
      }
    }
    String code = ScalacCheck.GENERIC_CODE;
    if (Objects.equals(severity, "error") && file.isEmpty() && text.contains("-Werror")) {
      code = ScalacCheck.WERROR_CODE;
    }
    return new Entry(file, lineNumber, column, severity, code, Diagnostics.stable(text, names));
  }
}
