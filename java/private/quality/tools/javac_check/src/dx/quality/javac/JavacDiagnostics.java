package dx.quality.javac;

import dx.quality.worker.Diagnostics;
import dx.quality.worker.Diagnostics.Entry;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Objects;
import javax.tools.Diagnostic;
import javax.tools.JavaFileObject;

/** Turns javac diagnostics into log entries. */
final class JavacDiagnostics {
  /** The code of the error reported when {@code -Werror} turned warnings into a failure. */
  private static final String WERROR_CODE = "compiler.err.warnings.and.werror";

  /** The code of the error that carries what javac wrote when it failed with no diagnostic. */
  private static final String OUTPUT_CODE = "compiler.err.no.diagnostic";

  private JavacDiagnostics() {}

  static List<Entry> convert(
      final List<Diagnostic<? extends JavaFileObject>> diagnostics,
      final Map<String, String> names) {
    final List<Entry> entries = new ArrayList<>();
    for (final Diagnostic<? extends JavaFileObject> diagnostic : diagnostics) {
      if (!ignored(diagnostic.getCode())) {
        entries.add(entry(diagnostic, names));
      }
    }
    return entries;
  }

  static boolean hasWarning(final List<Entry> entries) {
    return entries.stream().anyMatch(entry -> Objects.equals(entry.severity(), "warning"));
  }

  static Entry werror() {
    return failure(WERROR_CODE, "warnings found and -Werror specified");
  }

  private static Entry failure(final String code, final String message) {
    return new Entry("", 0, 0, "error", code, message);
  }

  static boolean hasError(final List<Entry> entries) {
    return entries.stream().anyMatch(entry -> Objects.equals(entry.severity(), "error"));
  }

  static Entry output(final String text) {
    return failure(OUTPUT_CODE, text.strip());
  }

  private static boolean ignored(final String code) {
    return switch (code) {
      case "compiler.warn.proc.unmatched.processor.options",
          "compiler.warn.big.major.version",
          "compiler.warn.proc.processor.incompatible.source.version",
          "compiler.warn.unknown.enum.constant",
          "compiler.warn.unknown.enum.constant.reason",
          "compiler.warn.annotation.method.not.found",
          "compiler.warn.annotation.method.not.found.reason" ->
          true;
      default -> false;
    };
  }

  private static Entry entry(
      final Diagnostic<? extends JavaFileObject> diagnostic, final Map<String, String> names) {
    final String file = fileName(diagnostic.getSource(), names);
    final boolean located =
        !file.isEmpty() && diagnostic.getLineNumber() > 0 && diagnostic.getColumnNumber() > 0;
    return new Entry(
        file,
        located ? diagnostic.getLineNumber() : 0,
        located ? diagnostic.getColumnNumber() : 0,
        severity(diagnostic.getKind()),
        String.valueOf(diagnostic.getCode()),
        Diagnostics.stable(diagnostic.getMessage(Locale.ROOT), names));
  }

  private static String fileName(final JavaFileObject source, final Map<String, String> names) {
    if (source == null) {
      return "";
    }
    final String name = source.getName();
    return names.getOrDefault(name, name);
  }

  private static String severity(final Diagnostic.Kind kind) {
    return switch (kind) {
      case ERROR -> "error";
      case WARNING, MANDATORY_WARNING -> "warning";
      default -> "note";
    };
  }
}
