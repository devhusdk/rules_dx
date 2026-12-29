package dx.java.maven;

import java.io.IOException;

/** A repository did not give a clear answer, so the file may or may not be there. */
final class Unfetched extends IOException {
  private static final long serialVersionUID = 1L;

  Unfetched(final String message) {
    super(message);
  }

  Unfetched(final String message, final Throwable cause) {
    super(message, cause);
  }
}
