package dx.quality.worker;

import java.io.IOException;
import java.io.Reader;

/** A character stream with one character of lookahead. */
final class JsonSource {
  /** The marker for no lookahead character. */
  private static final int NONE = -2;

  /** The source of the JSON text. */
  private final Reader reader;

  /** The next character when already read, else {@link #NONE}. */
  private int peeked = NONE;

  JsonSource(final Reader reader) {
    this.reader = reader;
  }

  int peek() throws IOException {
    if (peeked == NONE) {
      peeked = reader.read();
    }
    return peeked;
  }

  int next() throws IOException {
    final int current = peek();
    peeked = NONE;
    return current;
  }

  int skipSpace() throws IOException {
    while (isSpace(peek())) {
      next();
    }
    return peek();
  }

  void expect(final char want) throws IOException {
    final int got = next();
    if (got != want) {
      throw new IOException("bad JSON: expected '" + want + "', got " + describe(got));
    }
  }

  static String describe(final int current) {
    return current == -1 ? "end of input" : "'" + (char) current + "'";
  }

  private static boolean isSpace(final int current) {
    return current == ' ' || current == '\n' || current == '\r' || current == '\t';
  }
}
