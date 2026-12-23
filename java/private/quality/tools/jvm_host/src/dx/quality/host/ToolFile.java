package dx.quality.host;

import java.io.File;
import java.io.FileDescriptor;
import java.io.FileInputStream;
import java.io.IOException;

/**
 * What the classes of a jar {@link ToolJars} wrote create and extend for a {@link FileInputStream},
 * so that a file the tool leaves open is closed when its run ends, as the end of its process would.
 */
public class ToolFile extends FileInputStream {
  /** The open file. */
  private final Opened opened = new Opened();

  /** Opens the file at {@code name}. */
  public ToolFile(final String name) throws IOException {
    this(new File(name));
  }

  /** Opens {@code file}. */
  public ToolFile(final File file) throws IOException {
    super(file);
    opened.closer = super::close;
    opened.hold();
  }

  /** Reads {@code descriptor}, which stays open until whoever opened it closes it. */
  public ToolFile(final FileDescriptor descriptor) {
    super(descriptor);
    opened.closer = super::close;
  }

  @Override
  public void close() throws IOException {
    opened.release();
  }
}
