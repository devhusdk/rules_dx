package dx.quality.host;

import dx.quality.worker.CompilerLoader;
import dx.quality.worker.CompilerLoader.LoaderTask;
import java.io.IOException;
import java.util.List;

/**
 * Runs a compiler this process keeps loaded, and closes the jars and class loaders of plugins and
 * macros it leaves open for the end of its process.
 */
public final class CompilerRun {
  private CompilerRun() {}

  /** Runs {@code task} with the loader of the compiler's {@code jars}. */
  public static <T> T within(final List<String> jars, final LoaderTask<T> task)
      throws IOException, ReflectiveOperationException {
    try {
      return CompilerLoader.within(
          jars,
          task,
          (urls, jdk) -> RewritingLoader.over(urls, new ExitCallLoader(jdk), ToolJars::closing));
    } finally {
      Opened.closeAll();
    }
  }
}
