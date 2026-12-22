package dx.quality.host;

/** Shows a tool the JDK and the one class of the host that its jars call. */
final class ExitCallLoader extends ClassLoader {
  ExitCallLoader(final ClassLoader jdk) {
    super(jdk);
  }

  @Override
  protected Class<?> findClass(final String name) throws ClassNotFoundException {
    return name.equals(ExitCall.class.getName()) ? ExitCall.class : super.findClass(name);
  }
}
