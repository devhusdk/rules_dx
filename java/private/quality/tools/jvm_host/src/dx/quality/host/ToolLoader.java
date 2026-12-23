package dx.quality.host;

import java.io.IOException;
import java.net.URL;
import java.net.URLClassLoader;
import java.net.URLStreamHandlerFactory;

/**
 * What a hosted tool gets for a {@link URLClassLoader}, closed when its run ends like {@code
 * ToolFile}.
 */
public class ToolLoader extends URLClassLoader {
  /** The open jars. */
  private final Opened opened = new Opened();

  /** Loads classes from {@code urls}. */
  public ToolLoader(final URL... urls) {
    this(urls, getSystemClassLoader());
  }

  /** Loads classes from {@code parent}, then from {@code urls}. */
  public ToolLoader(final URL[] urls, final ClassLoader parent) {
    this(urls, parent, null);
  }

  /** Loads classes from {@code parent}, then from {@code urls} as {@code factory} opens them. */
  public ToolLoader(
      final URL[] urls, final ClassLoader parent, final URLStreamHandlerFactory factory) {
    this(null, urls, parent, factory);
  }

  /** Loads classes from {@code parent}, then from {@code urls}, under {@code name}. */
  public ToolLoader(final String name, final URL[] urls, final ClassLoader parent) {
    this(name, urls, parent, null);
  }

  /** Loads classes as the constructor above, from {@code urls} as {@code factory} opens them. */
  public ToolLoader(
      final String name,
      final URL[] urls,
      final ClassLoader parent,
      final URLStreamHandlerFactory factory) {
    super(name, urls, parent, factory);
    opened.closer = super::close;
    opened.hold();
  }

  @Override
  public void close() throws IOException {
    opened.release();
  }
}
