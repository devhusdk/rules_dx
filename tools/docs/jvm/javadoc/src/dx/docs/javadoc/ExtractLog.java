package dx.docs.javadoc;

import java.io.PrintStream;
import java.nio.charset.StandardCharsets;

/** The UTF-8 error stream the extractor reports on. */
final class ExtractLog {
  /** Standard error with UTF-8 output that flushes on every line. */
  /* default */ static final PrintStream ERR =
      new PrintStream(System.err, true, StandardCharsets.UTF_8);

  private ExtractLog() {}
}
