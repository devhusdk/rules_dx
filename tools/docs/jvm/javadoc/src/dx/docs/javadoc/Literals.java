package dx.docs.javadoc;

import java.util.Locale;

/** Prints constant values as Java source literals. */
final class Literals {
  /** The first character that is not a control character. */
  private static final char FIRST_PRINTABLE = 0x20;

  private Literals() {}

  /** The source text of a constant value. */
  /* default */ static String source(final Object value) {
    if (value instanceof String string) {
      return string(string);
    }
    if (value instanceof Character character) {
      return character(character);
    }
    if (value instanceof Long) {
      return value + "L";
    }
    if (value instanceof Float) {
      return value + "f";
    }
    return value.toString();
  }

  private static String character(final char value) {
    return switch (value) {
      case '\'', '\\' -> "'\\" + value + "'";
      default -> value < FIRST_PRINTABLE ? "'" + unicode(value) + "'" : "'" + value + "'";
    };
  }

  private static String string(final String value) {
    final StringBuilder out = new StringBuilder("\"");
    for (int index = 0; index < value.length(); index++) {
      out.append(escaped(value.charAt(index)));
    }
    return out.append('"').toString();
  }

  private static String escaped(final char value) {
    return switch (value) {
      case '"', '\\' -> "\\" + value;
      case '\n' -> "\\n";
      case '\r' -> "\\r";
      case '\t' -> "\\t";
      default -> value < FIRST_PRINTABLE ? unicode(value) : String.valueOf(value);
    };
  }

  private static String unicode(final char value) {
    return String.format(Locale.ROOT, "\\u%04x", (int) value);
  }
}
