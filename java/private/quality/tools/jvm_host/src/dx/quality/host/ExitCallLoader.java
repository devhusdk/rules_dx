package dx.quality.host;

/** Shows a tool the JDK and the classes of the host that its jars call. */
final class ExitCallLoader extends ClassLoader {
  ExitCallLoader(final ClassLoader jdk) {
    super(jdk);
  }

  @Override
  protected Class<?> findClass(final String name) throws ClassNotFoundException {
    if (name.equals(ExitCall.class.getName())) {
      return ExitCall.class;
    }
    return name.equals(ToolFile.class.getName()) ? ToolFile.class : super.findClass(name);
  }
}
