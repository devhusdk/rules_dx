package dx.quality.worker;

import java.io.IOException;
import java.io.Reader;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * The little JSON the worker protocol needs: read one value from a stream, quote one string.
 *
 * <p>Bazel may write a request across several lines, so values are read by structure, not by line.
 * Numbers come back as {@link Double} or {@link Long}, objects as {@link Map}, arrays as {@link
 * List}.
 */
final class Json {
  /** The newline literal. */
  private static final char NEWLINE = '\n';

  /** The return literal. */
  private static final char RETURN = '\r';

  /** The tab literal. */
  private static final char TAB = '\t';

  /** The first printable literal. */
  private static final int FIRST_PRINTABLE = 0x20;

  /** The close brace literal. */
  private static final char CLOSE_BRACE = '}';

  /** The comma literal. */
  private static final char COMMA = ',';

  /** The close bracket literal. */
  private static final char CLOSE_BRACKET = ']';

  /** The quote literal. */
  private static final char QUOTE_CHAR = '"';

  /** The backslash literal. */
  private static final char BACKSLASH = '\\';

  /** The esc b literal. */
  private static final char ESC_B = 'b';

  /** The esc f literal. */
  private static final char ESC_F = 'f';

  /** The esc n literal. */
  private static final char ESC_N = 'n';

  /** The esc r literal. */
  private static final char ESC_R = 'r';

  /** The esc t literal. */
  private static final char ESC_T = 't';

  /** The esc u literal. */
  private static final char ESC_U = 'u';

  /** The source of the JSON text. */
  private final Reader reader;

  /** The next character when already read, else -2. */
  private int peeked = -2;

  private Json(final Reader reader) {
    this.reader = reader;
  }

  /** The next value, or null when the stream ends before one starts. */
  /* default */ static Object read(final Reader reader) throws IOException {
    final Json json = new Json(reader);
    if (json.skipSpace() == -1) {
      return null;
    }
    return json.value();
  }

  /* default */ static String quote(final String text) {
    final StringBuilder out = new StringBuilder(text.length() + 2).append('"');
    for (int i = 0; i < text.length(); i++) {
      final char letter = text.charAt(i);
      if (letter == '"' || letter == '\\') {
        out.append('\\').append(letter);
      } else if (letter == NEWLINE) {
        out.append("\\n");
      } else if (letter == RETURN) {
        out.append("\\r");
      } else if (letter == TAB) {
        out.append("\\t");
      } else if (letter < FIRST_PRINTABLE) {
        out.append(String.format("\\u%04x", (int) letter));
      } else {
        out.append(letter);
      }
    }
    return out.append('"').toString();
  }

  private int peek() throws IOException {
    if (peeked == -2) {
      peeked = reader.read();
    }
    return peeked;
  }

  private int next() throws IOException {
    final int current = peek();
    peeked = -2;
    return current;
  }

  private int skipSpace() throws IOException {
    while (peek() == ' ' || peek() == '\n' || peek() == '\r' || peek() == '\t') {
      next();
    }
    return peek();
  }

  private void expect(final char want) throws IOException {
    final int got = next();
    if (got != want) {
      throw new IOException("bad JSON: expected '" + want + "', got " + describe(got));
    }
  }

  private static String describe(final int current) {
    return current == -1 ? "end of input" : "'" + (char) current + "'";
  }

  private Object value() throws IOException {
    final int current = skipSpace();
    switch (current) {
      case '{':
        return object();
      case '[':
        return array();
      case '"':
        return string();
      case 't':
        word("true");
        return Boolean.TRUE;
      case 'f':
        word("false");
        return Boolean.FALSE;
      case 'n':
        word("null");
        return null;
      default:
        if (current == '-' || (current >= '0' && current <= '9')) {
          return number();
        }
        throw new IOException("bad JSON: unexpected " + describe(current));
    }
  }

  private Map<String, Object> object() throws IOException {
    expect('{');
    final Map<String, Object> map = new LinkedHashMap<>();
    if (skipSpace() == CLOSE_BRACE) {
      next();
      return map;
    }
    while (true) {
      skipSpace();
      final String key = string();
      skipSpace();
      expect(':');
      map.put(key, value());
      final int current = skipSpace();
      next();
      if (current == CLOSE_BRACE) {
        return map;
      }
      if (current != COMMA) {
        throw new IOException("bad JSON: expected ',' or '}', got " + describe(current));
      }
    }
  }

  private List<Object> array() throws IOException {
    expect('[');
    final List<Object> list = new ArrayList<>();
    if (skipSpace() == CLOSE_BRACKET) {
      next();
      return list;
    }
    while (true) {
      list.add(value());
      final int current = skipSpace();
      next();
      if (current == CLOSE_BRACKET) {
        return list;
      }
      if (current != COMMA) {
        throw new IOException("bad JSON: expected ',' or ']', got " + describe(current));
      }
    }
  }

  private String string() throws IOException {
    expect('"');
    final StringBuilder out = new StringBuilder();
    while (true) {
      final int current = next();
      if (current == -1) {
        throw new IOException("bad JSON: unterminated string");
      }
      if (current == QUOTE_CHAR) {
        return out.toString();
      }
      if (current == BACKSLASH) {
        unescape(out);
      } else {
        out.append((char) current);
      }
    }
  }

  private void unescape(final StringBuilder out) throws IOException {
    final int escape = next();
    if (escape == '"' || escape == '\\' || escape == '/') {
      out.append((char) escape);
    } else if (escape == ESC_B) {
      out.append('\b');
    } else if (escape == ESC_F) {
      out.append('\f');
    } else if (escape == ESC_N) {
      out.append('\n');
    } else if (escape == ESC_R) {
      out.append('\r');
    } else if (escape == ESC_T) {
      out.append('\t');
    } else if (escape == ESC_U) {
      out.append(hex());
    } else {
      throw new IOException("bad JSON: bad escape " + describe(escape));
    }
  }

  private char hex() throws IOException {
    final char[] digits = new char[4];
    for (int i = 0; i < 4; i++) {
      final int hex = next();
      if (hex == -1) {
        throw new IOException("bad JSON: unterminated escape");
      }
      digits[i] = (char) hex;
    }
    try {
      return (char) Integer.parseInt(new String(digits), 16);
    } catch (NumberFormatException err) {
      throw new IOException("bad JSON: bad escape \\u" + new String(digits), err);
    }
  }

  private Object number() throws IOException {
    final StringBuilder text = new StringBuilder();
    while (true) {
      final int current = peek();
      if (current == '-'
          || current == '+'
          || current == '.'
          || current == 'e'
          || current == 'E'
          || (current >= '0' && current <= '9')) {
        text.append((char) next());
      } else {
        break;
      }
    }
    final String value = text.toString();
    try {
      if (value.contains(".") || value.contains("e") || value.contains("E")) {
        return Double.parseDouble(value);
      }
      return Long.parseLong(value);
    } catch (NumberFormatException err) {
      throw new IOException("bad JSON: bad number " + value, err);
    }
  }

  private void word(final String word) throws IOException {
    for (int i = 0; i < word.length(); i++) {
      final int current = next();
      if (current != word.charAt(i)) {
        throw new IOException("bad JSON: expected " + word + ", got " + describe(current));
      }
    }
  }
}
