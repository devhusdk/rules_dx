package dx.quality.host;

import java.io.IOException;
import java.io.InputStream;
import java.net.URL;
import java.net.URLClassLoader;
import java.util.List;

/** Loads the classes of jars as {@link Rewrite} changes them. */
final class RewritingLoader extends URLClassLoader {
  /** The change. */
  private final Rewrite rewrite;

  private RewritingLoader(final List<URL> urls, final ClassLoader parent, final Rewrite rewrite) {
    super(urls.toArray(new URL[0]), parent);
    this.rewrite = rewrite;
  }

  /** Loads the jars at {@code urls} for classes that {@code parent} does not have. */
  static ClassLoader over(final List<URL> urls, final ClassLoader parent, final Rewrite rewrite) {
    return new RewritingLoader(urls, parent, rewrite);
  }

  @Override
  protected Class<?> findClass(final String name) throws ClassNotFoundException {
    final URL found = findResource(name.replace('.', '/') + ".class");
    if (found == null) {
      throw new ClassNotFoundException(name);
    }
    try (InputStream in = found.openStream()) {
      final byte[] bytes = rewrite.of(in.readAllBytes());
      return defineClass(name, bytes, 0, bytes.length);
    } catch (IOException err) {
      throw new ClassNotFoundException(name, err);
    }
  }

  /** Changes a class file. */
  @FunctionalInterface
  interface Rewrite {
    /** The class file to load for {@code bytes}. */
    byte[] of(byte[] bytes) throws IOException;
  }
}
