package dx.quality.worker;

import java.io.Closeable;
import java.io.IOException;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.locks.ReentrantLock;

/** Hands out one class loader per toolchain's compiler jars and keeps it for later requests. */
public final class CompilerLoader {
  /** The lock. */
  private static final ReentrantLock LOCK = new ReentrantLock();

  /** The loaders by jar paths, one per toolchain a worker serves. */
  private static final Map<List<String>, Cached> CACHE = new HashMap<>();

  /** Tests for cached. */
  private static final class Cached {
    /** The jar sizes and times the loader was opened over. */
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
    final List<String> paths = new ArrayList<>();
    final URL[] urls = new URL[jars.size()];
    for (int i = 0; i < urls.length; i++) {
      final Path jar = Path.of(jars.get(i));
      paths.add(jar.toString());
      wanted.add(jar + "\0" + Files.size(jar) + "\0" + Files.getLastModifiedTime(jar).toMillis());
      urls[i] = jar.toUri().toURL();
    }
    LOCK.lock();
    try {
      final Cached held = CACHE.remove(paths);
      if (held != null && wanted.equals(held.key)) {
        CACHE.put(paths, held);
        return held.loader;
      }
      // The jars changed on disk, so the old loader is dead; drop it before closing so a close
      // that throws leaves no dead loader cached.
      if (held != null && held.loader instanceof Closeable closeable) {
        closeable.close();
      }
      final ClassLoader opened = factory.open(urls, ClassLoader.getPlatformClassLoader());
      CACHE.put(paths, new Cached(wanted, opened));
      return opened;
    } finally {
      LOCK.unlock();
    }
  }

  /** Opens a loader over {@code urls}; a test replaces it to make closing fail. */
  @FunctionalInterface
  /* default */ interface Factory {
    /** Handles open. */
    ClassLoader open(URL[] urls, ClassLoader parent);
  }
}
