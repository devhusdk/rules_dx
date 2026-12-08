package dx.docs.jvm;

import java.util.List;
import java.util.Locale;

/** Writes strings as JSON text. */
final class JsonText {
  /** The first character that is not a control character. */
  private static final char FIRST_PRINTABLE = 0x20;

  /** The delete control character, which JSON does not require escaping but the record does. */
  private static final char DELETE = 0x7f;

  private JsonText() {}

  /**
   * Appends a quoted, escaped string; control characters and lone surrogates become unicode
   * escapes.
   */
  /* default */ static void quote(final StringBuilder out, final String text) {
    out.append('"');
    for (int index = 0; index < text.length(); index++) {
      final char unit = text.charAt(index);
      final String named = namedEscape(unit);
      if (named.isEmpty()) {
        out.append(needsUnicode(text, index) ? unicode(unit) : String.valueOf(unit));
      } else {
        out.append(named);
      }
    }
    out.append('"');
  }

  private static boolean needsUnicode(final String text, final int index) {
    final char unit = text.charAt(index);
    return unit < FIRST_PRINTABLE || unit == DELETE || lone(text, index);
  }

  private static String unicode(final char unit) {
    return String.format(Locale.ROOT, "\\u%04x", (int) unit);
  }

  private static String namedEscape(final char unit) {
    return switch (unit) {
      case '"' -> "\\\"";
      case '\\' -> "\\\\";
      case '\n' -> "\\n";
      case '\r' -> "\\r";
      case '\t' -> "\\t";
      case '\b' -> "\\b";
      case '\f' -> "\\f";
      default -> "";
    };
  }

  private static boolean lone(final String text, final int index) {
    final char unit = text.charAt(index);
    if (Character.isHighSurrogate(unit)) {
      return index + 1 >= text.length() || !Character.isLowSurrogate(text.charAt(index + 1));
    }
    if (Character.isLowSurrogate(unit)) {
      return index == 0 || !Character.isHighSurrogate(text.charAt(index - 1));
    }
    return false;
  }

  /** Appends a JSON array of quoted strings. */
  /* default */ static void strings(final StringBuilder out, final List<String> values) {
    out.append('[');
    for (int index = 0; index < values.size(); index++) {
      if (index > 0) {
        out.append(',');
      }
      quote(out, values.get(index));
    }
    out.append(']');
  }
}
