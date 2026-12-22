package dx.quality.host;

import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.net.URI;
import java.net.URL;
import java.net.URLClassLoader;
import java.security.CodeSource;
import java.util.ArrayList;
import java.util.List;
import java.util.jar.JarEntry;
import java.util.jar.JarFile;
import java.util.zip.ZipFile;

/** Loads a tool's classes with every call of {@link System#exit} bound to {@link ExitCall#exit}. */
final class ToolLoader extends URLClassLoader {
  /** The class every tool sees although its jars do not hold it. */
  private static final String EXIT_CALL = ExitCall.class.getName();

  /** Whether a jar checks the signatures of its classes, as it does on a JVM's own class path. */
  private static final boolean VERIFY = true;

  /** The tool's jars, in class path order. */
  private final List<Jar> jars = new ArrayList<>();

  ToolLoader(final URL[] urls, final ClassLoader parent) throws IOException {
    super(urls, parent);
    for (final URL url : urls) {
      jars.add(Jar.open(url));
    }
  }

  /** An open jar and the URL it came from. */
  private record Jar(URL url, JarFile file) {
    private static Jar open(final URL url) throws IOException {
      final File path = new File(URI.create(url.toString()));
      return new Jar(url, new JarFile(path, VERIFY, ZipFile.OPEN_READ, Runtime.version()));
    }

    private byte[] read(final JarEntry entry) throws IOException {
      try (InputStream in = file.getInputStream(entry)) {
        return in.readAllBytes();
      }
    }
  }

  @Override
  protected Class<?> loadClass(final String name, final boolean resolve)
      throws ClassNotFoundException {
    return name.equals(EXIT_CALL) ? ExitCall.class : super.loadClass(name, resolve);
  }

  @Override
  protected Class<?> findClass(final String name) throws ClassNotFoundException {
    final String path = name.replace('.', '/') + ".class";
    for (final Jar jar : jars) {
      final JarEntry entry = jar.file().getJarEntry(path);
      if (entry != null) {
        try {
          return define(name, jar, entry);
        } catch (IOException err) {
          throw new ClassNotFoundException(name, err);
        }
      }
    }
    throw new ClassNotFoundException(name);
  }

  private Class<?> define(final String name, final Jar jar, final JarEntry entry)
      throws IOException {
    final String owner = name.substring(0, Math.max(0, name.lastIndexOf('.')));
    if (getDefinedPackage(owner) == null && jar.file().getManifest() != null) {
      definePackage(owner, jar.file().getManifest(), jar.url());
    }
    final byte[] bytes =
        ClassFile.rebound(
            jar.read(entry), "java/lang/System", "exit", "(I)V", EXIT_CALL.replace('.', '/'));
    return defineClass(
        name, bytes, 0, bytes.length, new CodeSource(jar.url(), entry.getCertificates()));
  }

  @Override
  public void close() throws IOException {
    super.close();
    for (final Jar jar : jars) {
      jar.file().close();
    }
  }
}
