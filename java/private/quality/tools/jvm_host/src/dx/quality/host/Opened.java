package dx.quality.host;

import java.io.Closeable;
import java.io.IOException;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;

/** A file or class loader a tool opened, which the end of the run closes if the tool does not. */
final class Opened {
  /** What the current run has open. */
  private static final Set<Opened> OPEN = ConcurrentHashMap.newKeySet();

  /** Closes it without the {@code close} of a tool's class, as the end of a process would. */
  Closeable closer;

  /** Has the current run hold it open from now on. */
  void hold() {
    OPEN.add(this);
  }

  /** Closes what the run that ended left open. */
  static void closeAll() throws IOException {
    for (final Opened opened : OPEN) {
      opened.release();
    }
  }

  /** Closes it now. */
  void release() throws IOException {
    OPEN.remove(this);
    closer.close();
  }
}
