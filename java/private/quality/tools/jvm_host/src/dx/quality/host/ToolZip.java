package dx.quality.host;

import java.io.File;
import java.io.IOException;
import java.nio.charset.Charset;
import java.nio.charset.StandardCharsets;
import java.util.zip.ZipFile;

/**
 * What a hosted tool gets for a {@link ZipFile}, closed when its run ends like {@link ToolFile}.
 */
public class ToolZip extends ZipFile {
  /** The open file. */
  private final Opened opened = new Opened();

  /** Opens the file at {@code name}. */
  public ToolZip(final String name) throws IOException {
    this(new File(name));
  }

  /** Opens the file at {@code name}, whose names are in {@code charset}. */
  public ToolZip(final String name, final Charset charset) throws IOException {
    this(new File(name), charset);
  }

  /** Opens {@code file}. */
  public ToolZip(final File file) throws IOException {
    this(file, OPEN_READ);
  }

  /** Opens {@code file}, whose names are in {@code charset}. */
  public ToolZip(final File file, final Charset charset) throws IOException {
    this(file, OPEN_READ, charset);
  }

  /** Opens {@code file} in {@code mode}. */
  public ToolZip(final File file, final int mode) throws IOException {
    this(file, mode, StandardCharsets.UTF_8);
  }

  /** Opens {@code file}, whose names are in {@code charset}, in {@code mode}. */
  public ToolZip(final File file, final int mode, final Charset charset) throws IOException {
    super(file, mode, charset);
    opened.closer = super::close;
    opened.hold();
  }

  @Override
  public void close() throws IOException {
    opened.release();
  }
}
