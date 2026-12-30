package demo;

import java.util.logging.Level;
import java.util.logging.Logger;

/** Logs a greeting. */
public final class Main {
  /** Logger. */
  private static final Logger LOG = Logger.getLogger(Main.class.getName());

  private Main() {}

  /** Entry point. */
  public static void main(final String[] args) {
    if (LOG.isLoggable(Level.INFO)) {
      LOG.info(Greet.greet("world"));
    }
  }
}
