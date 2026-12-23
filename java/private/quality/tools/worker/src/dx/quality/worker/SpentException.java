package dx.quality.worker;

import java.io.IOException;

/** A job's failure that leaves this JVM unfit for another request. */
public final class SpentException extends IOException {
  private static final long serialVersionUID = 1L;

  /** A failure described by {@code message}. */
  public SpentException(final String message) {
    super(message);
  }
}
