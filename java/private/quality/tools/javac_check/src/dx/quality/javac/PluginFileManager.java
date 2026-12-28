package dx.quality.javac;

import com.sun.tools.javac.api.ClientCodeWrapper;
import com.sun.tools.javac.file.CacheFSInfo;
import com.sun.tools.javac.file.JavacFileManager;
import com.sun.tools.javac.util.Context;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.charset.StandardCharsets;
import java.util.Locale;
import javax.tools.DiagnosticListener;
import javax.tools.JavaFileObject;

/**
 * Loads the annotation processors of one check on top of a loader that later checks share. Javac
 * would load and warm up Error Prone again for each check. It has to be a file manager of javac's
 * own that javac trusts: with any other, javac rejects {@code --release} and leaves out warnings.
 */
@ClientCodeWrapper.Trusted
final class PluginFileManager extends JavacFileManager {
  /** The parent of the loader javac closes after the check. */
  private final ClassLoader shared;

  private PluginFileManager(final Context context, final ClassLoader shared) {
    super(context, /* register= */ true, StandardCharsets.UTF_8);
    this.shared = shared;
  }

  static PluginFileManager open(
      final DiagnosticListener<JavaFileObject> listener, final ClassLoader shared) {
    final Context context = new Context();
    context.put(Locale.class, Locale.ROOT);
    context.put(DiagnosticListener.class, listener);
    CacheFSInfo.preRegister(context);
    return new PluginFileManager(context, shared);
  }

  @Override
  protected ClassLoader getClassLoader(final URL[] urls) {
    return URLClassLoader.newInstance(urls, shared);
  }
}
