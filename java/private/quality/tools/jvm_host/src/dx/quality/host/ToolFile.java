package dx.quality.host;

import java.io.File;
import java.io.FileDescriptor;
import java.io.FileInputStream;
import java.io.IOException;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;

/**
 * What the classes of a jar {@link ToolJars} wrote create and extend for a {@link FileInputStream},
 * so that a file the tool leaves open is closed when its run ends, as the end of its process would.
 */
public class ToolFile extends FileInputStream {
  /** The files the current run has open. */
  private static final Set<Opened> OPEN = ConcurrentHashMap.newKeySet();

  /** This file's entry in {@link #OPEN}, which holds it if this opened the file. */
  private final Opened entry;

  /** Opens the file at {@code name}. */
  public ToolFile(final String name) throws IOException {
    this(new File(name));
  }

  /** Opens {@code file}. */
  public ToolFile(final File file) throws IOException {
    super(file);
    entry = new Opened();
    entry.file = this;
    OPEN.add(entry);
  }

  /** Reads {@code descriptor}, which stays open until whoever opened it closes it. */
  public ToolFile(final FileDescriptor descriptor) {
    super(descriptor);
    entry = new Opened();
  }

  @Override
  public void close() throws IOException {
    release();
  }

  /** Closes the files the run that ended left open. */
  static void closeAll() throws IOException {
    for (final Opened open : OPEN) {
      open.file.release();
    }
  }

  /**
   * Closes the file without the {@link #close} of a tool's class, as the end of a process would.
   */
  private void release() throws IOException {
    OPEN.remove(entry);
    super.close();
  }

  /** A file a tool opened. */
  private static final class Opened {
    /** The stream that reads it. */
    private ToolFile file;
  }
}
