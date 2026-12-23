package dx.quality.worker;

import java.io.IOException;
import java.io.Reader;
import java.util.Locale;

/** The JSON the worker protocol needs: read one value from a stream, quote one string. */
public final class JsonText {
  /** The first printable character. */
  private static final int FIRST_PRINTABLE = 0x20;

  private JsonText() {}

  /** The next value, or null when the stream ends before one starts. */
  public static Object read(final Reader reader) throws IOException {
    final JsonSource source = new JsonSource(reader);
    if (source.skipSpace() == -1) {
      return null;
    }
    return new JsonParser(source).value();
  }

  /** {@code text} as a JSON string. */
  public static String quote(final String text) {
    final StringBuilder out = new StringBuilder(text.length() + 2).append('"');
    for (int i = 0; i < text.length(); i++) {
      final char letter = text.charAt(i);
      switch (letter) {
        case '"', '\\' -> out.append('\\').append(letter);
        case '\n' -> out.append("\\n");
        case '\r' -> out.append("\\r");
        case '\t' -> out.append("\\t");
        default -> {
          if (letter < FIRST_PRINTABLE) {
            out.append(String.format(Locale.ROOT, "\\u%04x", (int) letter));
          } else {
            out.append(letter);
          }
        }
      }
    }
    return out.append('"').toString();
  }
}
