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
  private static final Set<FileDescriptor> OPEN = ConcurrentHashMap.newKeySet();

  /** Opens the file at {@code name}. */
  public ToolFile(final String name) throws IOException {
    super(opened(new File(name)));
  }

  /** Opens {@code file}. */
  public ToolFile(final File file) throws IOException {
    super(opened(file));
  }

  /** Reads {@code descriptor}, which stays open until whoever opened it closes it. */
  public ToolFile(final FileDescriptor descriptor) {
    super(descriptor);
  }

  /** Opens {@code file} and returns its descriptor. */
  private static FileDescriptor opened(final File file) throws IOException {
    return recorded(new FileInputStream(file));
  }

  /** Records {@code file} as open and returns its descriptor. */
  private static FileDescriptor recorded(final FileInputStream file) throws IOException {
    OPEN.add(file.getFD());
    return file.getFD();
  }

  @Override
  public void close() throws IOException {
    OPEN.remove(getFD());
    super.close();
  }

  /** Closes the files the run that ended left open. */
  static void closeAll() throws IOException {
    for (final FileDescriptor file : OPEN) {
      release(file);
    }
  }

  private static void release(final FileDescriptor file) throws IOException {
    new ToolFile(file).close();
  }
}
