package dx.quality.host;

import java.util.List;

/** Shows a tool the JDK and the classes of the host that its jars call. */
final class ExitCallLoader extends ClassLoader {
  ExitCallLoader(final ClassLoader jdk) {
    super(jdk);
  }

  @Override
  protected Class<?> findClass(final String name) throws ClassNotFoundException {
    for (final Class<?> shown :
        List.of(ExitCall.class, ToolFile.class, ToolJar.class, ToolLoader.class, ToolZip.class)) {
      if (shown.getName().equals(name)) {
        return shown;
      }
    }
    return super.findClass(name);
  }
}
