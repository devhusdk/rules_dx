package dx.quality.worker;

import java.io.Closeable;
import java.io.IOException;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.atomic.AtomicReference;

/**
 * Hands out the class loader over a toolchain's compiler jars and keeps the last one.
 *
 * <p>Loading and JIT-warming kotlinc or scalac is most of a small check's cost, so a persistent
 * worker reuses the loader while requests name the same jars. The key is each jar's path, size and
 * modification time (following symlinks, as sandbox inputs are links), so a toolchain that changes
 * under the same path gets a fresh loader. Only one loader is kept: a build normally uses one
 * toolchain per language, and holding several compilers would multiply the worker's heap.
 */
public final class CompilerLoader {
  /** The lock. */
  private static final Object LOCK = new Object();

  /** The cache. */
  private static final AtomicReference<Cached> CACHE = new AtomicReference<>();

  /** Tests for cached. */
  private static final class Cached {
    /** The key. */
    private final List<String> key;

    /** The loader. */
    private final ClassLoader loader;

    private Cached(final List<String> key, final ClassLoader loader) {
      this.key = key;
      this.loader = loader;
    }
  }

  private CompilerLoader() {}

  /** The loader for {@code jars}; callers must not close it. */
  public static ClassLoader get(final List<String> jars) throws IOException {
    return get(jars, URLClassLoader::new);
  }

  /* default */ static ClassLoader get(final List<String> jars, final Factory factory)
      throws IOException {
    final List<String> wanted = new ArrayList<>();
    final URL[] urls = new URL[jars.size()];
    for (int i = 0; i < urls.length; i++) {
      final Path jar = Path.of(jars.get(i));
      wanted.add(jar + "\0" + Files.size(jar) + "\0" + Files.getLastModifiedTime(jar).toMillis());
      urls[i] = jar.toUri().toURL();
    }
    synchronized (LOCK) {
      final Cached held = CACHE.get();
      if (held != null && wanted.equals(held.key)) {
        return held.loader;
      }
      // Forget the old loader before closing it: a close that throws must not leave a dead loader
      // cached for the next request with the same jars.
      CACHE.set(null);
      if (held != null && held.loader instanceof Closeable closeable) {
        closeable.close();
      }
      final ClassLoader opened = factory.open(urls, ClassLoader.getPlatformClassLoader());
      CACHE.set(new Cached(wanted, opened));
      return opened;
    }
  }

  /** Opens a loader over {@code urls}; a test replaces it to make closing fail. */
  @FunctionalInterface
  /* default */ interface Factory {
    /** Handles open. */
    ClassLoader open(URL[] urls, ClassLoader parent);
  }
}
