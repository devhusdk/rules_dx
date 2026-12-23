package dx.quality.host;

import java.io.File;
import java.io.IOException;
import java.util.jar.JarFile;

/**
 * What a hosted tool gets for a {@link JarFile}, closed when its run ends like {@link ToolFile}.
 */
public class ToolJar extends JarFile {
  /** Whether a jar's signatures are checked if the tool does not say, as in {@link JarFile}. */
  private static final boolean VERIFY = true;

  /** The open file. */
  private final Opened opened = new Opened();

  /** Opens the jar at {@code name}. */
  public ToolJar(final String name) throws IOException {
    this(name, VERIFY);
  }

  /** Opens the jar at {@code name} and checks its signatures if {@code verify} says so. */
  public ToolJar(final String name, final boolean verify) throws IOException {
    this(new File(name), verify);
  }

  /** Opens {@code file}. */
  public ToolJar(final File file) throws IOException {
    this(file, VERIFY);
  }

  /** Opens {@code file} and checks its signatures if {@code verify} says so. */
  public ToolJar(final File file, final boolean verify) throws IOException {
    this(file, verify, OPEN_READ);
  }

  /** Opens {@code file} in {@code mode} and checks its signatures if {@code verify} says so. */
  public ToolJar(final File file, final boolean verify, final int mode) throws IOException {
    this(file, verify, mode, baseVersion());
  }

  /** Opens {@code file} as the constructor above, with the classes of {@code version}. */
  public ToolJar(
      final File file, final boolean verify, final int mode, final Runtime.Version version)
      throws IOException {
    super(file, verify, mode, version);
    opened.closer = super::close;
    opened.hold();
  }

  @Override
  public void close() throws IOException {
    opened.release();
  }
}
