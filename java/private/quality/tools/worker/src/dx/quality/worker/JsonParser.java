package dx.quality.worker;

import java.io.IOException;
import java.util.ArrayList;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/** Reads JSON values from a {@link JsonSource}. */
final class JsonParser {
  /** The characters besides digits that a number may hold. */
  private static final String NUMBER_MARKS = "-+.eE";

  /** The characters a string escape stands for. */
  private static final String ESCAPES = "\"\\/bfnrt";

  /** The characters the escapes in {@link #ESCAPES} decode to. */
  private static final String DECODED = "\"\\/\b\f\n\r\t";

  /** The close brace literal. */
  private static final char CLOSE_BRACE = '}';

  /** The close bracket literal. */
  private static final char CLOSE_BRACKET = ']';

  /** The comma literal. */
  private static final char COMMA = ',';

  /** The backslash literal. */
  private static final char BACKSLASH = '\\';

  /** The unicode escape letter. */
  private static final char UNICODE = 'u';

  /** The source of the JSON text. */
  private final JsonSource source;

  /* default */ JsonParser(final JsonSource source) {
    this.source = source;
  }

  /** Reads the next value. */
  /* default */ Object value() throws IOException {
    final int current = source.skipSpace();
    return switch (current) {
      case '{' -> object();
      case '[' -> array();
      case '"' -> string();
      case 't', 'f', 'n' -> literal(current);
      default -> {
        if (isNumberStart(current)) {
          yield number();
        }
        throw new IOException("bad JSON: unexpected " + JsonSource.describe(current));
      }
    };
  }

  private Object literal(final int first) throws IOException {
    return switch (first) {
      case 't' -> {
        word("true");
        yield true;
      }
      case 'f' -> {
        word("false");
        yield false;
      }
      default -> {
        word("null");
        yield null;
      }
    };
  }

  private Map<String, Object> object() throws IOException {
    source.expect('{');
    final Map<String, Object> map = Collections.synchronizedMap(new LinkedHashMap<>());
    if (source.skipSpace() == CLOSE_BRACE) {
      source.next();
      return map;
    }
    while (true) {
      source.skipSpace();
      final String key = string();
      source.skipSpace();
      source.expect(':');
      map.put(key, value());
      if (endOfItems(CLOSE_BRACE)) {
        return map;
      }
    }
  }

  private List<Object> array() throws IOException {
    source.expect('[');
    final List<Object> list = new ArrayList<>();
    if (source.skipSpace() == CLOSE_BRACKET) {
      source.next();
      return list;
    }
    while (true) {
      list.add(value());
      if (endOfItems(CLOSE_BRACKET)) {
        return list;
      }
    }
  }

  private boolean endOfItems(final char close) throws IOException {
    final int current = source.skipSpace();
    source.next();
    if (current == close) {
      return true;
    }
    if (current != COMMA) {
      throw new IOException(
          "bad JSON: expected ',' or '" + close + "', got " + JsonSource.describe(current));
    }
    return false;
  }

  private String string() throws IOException {
    source.expect('"');
    final StringBuilder out = new StringBuilder();
    int current = source.next();
    while (current != '"') {
      if (current == -1) {
        throw new IOException("bad JSON: unterminated string");
      }
      if (current == BACKSLASH) {
        out.append(escape(source.next()));
      } else {
        out.append((char) current);
      }
      current = source.next();
    }
    return out.toString();
  }

  private char escape(final int escape) throws IOException {
    if (escape == UNICODE) {
      return hex();
    }
    final int index = ESCAPES.indexOf(escape);
    if (index < 0) {
      throw new IOException("bad JSON: bad escape " + JsonSource.describe(escape));
    }
    return DECODED.charAt(index);
  }

  private char hex() throws IOException {
    final char[] digits = new char[4];
    for (int i = 0; i < digits.length; i++) {
      final int hex = source.next();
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
    while (isNumberPart(source.peek())) {
      text.append((char) source.next());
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
      final int current = source.next();
      if (current != word.charAt(i)) {
        throw new IOException(
            "bad JSON: expected " + word + ", got " + JsonSource.describe(current));
      }
    }
  }

  private static boolean isNumberStart(final int current) {
    return current == '-' || isDigit(current);
  }

  private static boolean isNumberPart(final int current) {
    return (current >= 0 && NUMBER_MARKS.indexOf(current) >= 0) || isDigit(current);
  }

  private static boolean isDigit(final int current) {
    return current >= '0' && current <= '9';
  }
}
