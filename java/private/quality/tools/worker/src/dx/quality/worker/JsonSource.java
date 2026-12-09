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

  /* default */ JsonSource(final Reader reader) {
    this.reader = reader;
  }

  /** The next character without consuming it, or -1 at the end. */
  /* default */ int peek() throws IOException {
    if (peeked == NONE) {
      peeked = reader.read();
    }
    return peeked;
  }

  /** The next character, consumed, or -1 at the end. */
  /* default */ int next() throws IOException {
    final int current = peek();
    peeked = NONE;
    return current;
  }

  /** Skips whitespace and returns the next character without consuming it. */
  /* default */ int skipSpace() throws IOException {
    while (isSpace(peek())) {
      next();
    }
    return peek();
  }

  /** Consumes one character that must be {@code want}. */
  /* default */ void expect(final char want) throws IOException {
    final int got = next();
    if (got != want) {
      throw new IOException("bad JSON: expected '" + want + "', got " + describe(got));
    }
  }

  /** Names a character for an error message. */
  /* default */ static String describe(final int current) {
    return current == -1 ? "end of input" : "'" + (char) current + "'";
  }

  private static boolean isSpace(final int current) {
    return current == ' ' || current == '\n' || current == '\r' || current == '\t';
  }
}
