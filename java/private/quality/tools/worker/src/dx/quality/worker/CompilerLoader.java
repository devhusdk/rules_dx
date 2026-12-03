package dx.quality.worker;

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
@SuppressWarnings("PMD.CloseResource") // the cached loader is closed when it is replaced
public final class CompilerLoader {
  private static final Object LOCK = new Object();
  private static final AtomicReference<Cached> CACHE = new AtomicReference<>();

  private static final class Cached {
    private final List<String> key;
    private final URLClassLoader loader;

    private Cached(List<String> key, URLClassLoader loader) {
      this.key = key;
      this.loader = loader;
    }
  }

  private CompilerLoader() {}

  /** The loader for {@code jars}; callers must not close it. */
  public static ClassLoader get(List<String> jars) throws IOException {
    return get(jars, URLClassLoader::new);
  }

  static ClassLoader get(List<String> jars, Factory factory) throws IOException {
    List<String> wanted = new ArrayList<>();
    URL[] urls = new URL[jars.size()];
    for (int i = 0; i < urls.length; i++) {
      Path jar = Path.of(jars.get(i));
      wanted.add(jar + "\0" + Files.size(jar) + "\0" + Files.getLastModifiedTime(jar).toMillis());
      urls[i] = jar.toUri().toURL();
    }
    synchronized (LOCK) {
      Cached held = CACHE.get();
      if (held != null && wanted.equals(held.key)) {
        return held.loader;
      }
      // Forget the old loader before closing it: a close that throws must not leave a dead loader
      // cached for the next request with the same jars.
      CACHE.set(null);
      if (held != null) {
        held.loader.close();
      }
      URLClassLoader opened = factory.open(urls, ClassLoader.getPlatformClassLoader());
      CACHE.set(new Cached(wanted, opened));
      return opened;
    }
  }

  /** Opens a loader over {@code urls}; a test replaces it to make closing fail. */
  @FunctionalInterface
  interface Factory {
    URLClassLoader open(URL[] urls, ClassLoader parent);
  }
}
