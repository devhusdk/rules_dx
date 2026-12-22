package dx.quality.worker;

import java.io.Closeable;
import java.io.IOException;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.locks.ReentrantLock;

/** Hands out one class loader per toolchain's compiler jars and keeps it for later requests. */
public final class CompilerLoader {
  /** The lock. */
  private static final ReentrantLock LOCK = new ReentrantLock();

  /** The loaders by jar paths, one per toolchain a worker serves. */
  private static final Map<List<String>, Cached> CACHE = new ConcurrentHashMap<>();

  /** A loader with the jar sizes and times it was opened over. */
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

  static ClassLoader get(final List<String> jars, final Factory factory) throws IOException {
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
      if (held != null && held.loader instanceof Closeable closeable) {
        try (closeable) {
          Objects.requireNonNull(closeable);
        }
      }
      final ClassLoader opened = factory.open(urls, ClassLoader.getPlatformClassLoader());
      CACHE.put(paths, new Cached(wanted, opened));
      return opened;
    } finally {
      LOCK.unlock();
    }
  }

  /** Runs {@code task} with the loader of {@code jars} as the thread's context class loader. */
  public static <T> T within(final List<String> jars, final LoaderTask<T> task)
      throws IOException, ReflectiveOperationException {
    return within(jars, task, URLClassLoader::new);
  }

  /**
   * Runs {@code task} like {@link #within(List, LoaderTask)}, with a loader {@code factory} opens.
   */
  public static <T> T within(
      final List<String> jars, final LoaderTask<T> task, final Factory factory)
      throws IOException, ReflectiveOperationException {
    final ClassLoader loader = get(jars, factory);
    final Thread thread = Thread.currentThread();
    final ClassLoader previous = thread.getContextClassLoader();
    try {
      thread.setContextClassLoader(loader);
      return task.run(loader);
    } finally {
      thread.setContextClassLoader(previous);
    }
  }

  /** Work that needs a toolchain's compiler loader. */
  @FunctionalInterface
  public interface LoaderTask<T> {
    /** Runs the work against {@code loader}. */
    T run(ClassLoader loader) throws IOException, ReflectiveOperationException;
  }

  /** Opens the loader of a toolchain. */
  @FunctionalInterface
  public interface Factory {
    /** Opens a loader over {@code urls} with {@code parent}. */
    ClassLoader open(URL[] urls, ClassLoader parent) throws IOException;
  }
}
