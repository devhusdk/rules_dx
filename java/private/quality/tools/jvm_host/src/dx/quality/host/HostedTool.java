package dx.quality.host;

import dx.quality.worker.CompilerLoader;
import java.io.IOException;
import java.io.OutputStream;
import java.io.PrintStream;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.net.InetAddress;
import java.net.URL;
import java.net.URLClassLoader;
import java.net.UnknownHostException;
import java.nio.charset.StandardCharsets;
import java.util.List;
import java.util.Properties;
import java.util.concurrent.atomic.AtomicReference;
import java.util.logging.LogManager;

/** A JVM tool that runs in this process and sees what a fresh JVM would give it. */
public final class HostedTool {
  /** Whether the hosted print streams flush on every line. */
  private static final boolean AUTO_FLUSH = true;

  /** Whether loading the entry class runs its static initializers, as a fresh JVM's launch does. */
  private static final boolean INITIALIZE = true;

  /** Wraps whatever the entry throws in an {@link InvocationTargetException}. */
  private static final Method INVOKE_WITH_ARGUMENTS;

  /** Standard output as every hosted run sees it. */
  private static final Routed OUT = new Routed();

  /** Standard error as every hosted run sees it. */
  private static final Routed ERR = new Routed();

  static {
    try {
      loadHostNameResolver();
      INVOKE_WITH_ARGUMENTS = MethodHandle.class.getMethod("invokeWithArguments", Object[].class);
    } catch (NoSuchMethodException | UnknownHostException err) {
      throw new ExceptionInInitializerError(err);
    }
  }

  /** The class that declares the entry method. */
  private final String owner;

  /** The entry method's name. */
  private final String method;

  /** The tool's jars, as {@link ToolJars} wrote them. */
  private final List<String> classpath;

  /** Loads {@link LocalHostResolver}, which the JVM only looks for on the first lookup. */
  private static void loadHostNameResolver() throws UnknownHostException {
    if (!InetAddress.getLocalHost().isLoopbackAddress()) {
      throw new UnknownHostException("the machine's own name is not loopback");
    }
  }

  private HostedTool(final String owner, final String method, final List<String> classpath) {
    this.owner = owner;
    this.method = method;
    this.classpath = List.copyOf(classpath);
  }

  /** The tool whose {@code entry} is {@code Class.method}, loaded from {@code classpath}. */
  public static HostedTool of(final String entry, final List<String> classpath) throws IOException {
    final int dot = entry.lastIndexOf('.');
    if (dot <= 0 || dot == entry.length() - 1) {
      throw new IOException("entry is not Class.method: " + entry);
    }
    return new HostedTool(entry.substring(0, dot), entry.substring(dot + 1), classpath);
  }

  /**
   * Runs the tool on {@code args} with {@code directory} as its {@code user.dir}, and returns the
   * exit code a fresh JVM would.
   */
  public int run(
      final List<String> args,
      final String directory,
      final OutputStream stdout,
      final OutputStream stderr)
      throws IOException {
    final Properties savedProperties = (Properties) System.getProperties().clone();
    OUT.route(stdout);
    ERR.route(stderr);
    System.setOut(OUT.stream);
    System.setErr(ERR.stream);
    System.setProperty("user.dir", directory);
    try {
      LogManager.getLogManager().readConfiguration();
      return CompilerLoader.within(
          classpath,
          loader -> invoke(loader, args),
          (urls, jdk) ->
              URLClassLoader.newInstance(urls.toArray(new URL[0]), new ExitCallLoader(jdk)));
    } catch (ReflectiveOperationException err) {
      throw new IOException("cannot run " + owner + "." + method, err);
    } finally {
      OUT.route(OutputStream.nullOutputStream());
      ERR.route(OutputStream.nullOutputStream());
      System.setProperties(savedProperties);
      ToolFile.closeAll();
    }
  }

  private int invoke(final ClassLoader loader, final List<String> args)
      throws ReflectiveOperationException {
    final Class<?> tool = Class.forName(owner, INITIALIZE, loader);
    final MethodHandle entry =
        MethodHandles.privateLookupIn(tool, MethodHandles.lookup())
            .unreflect(tool.getDeclaredMethod(method, String[].class))
            .asType(MethodType.methodType(Object.class, String[].class));
    try {
      return INVOKE_WITH_ARGUMENTS.invoke(
                  entry, (Object) new Object[] {args.toArray(String[]::new)})
              instanceof Integer code
          ? code
          : 0;
    } catch (InvocationTargetException thrown) {
      if (thrown.getCause() instanceof ExitCall exit) {
        return exit.code();
      }
      ERR.stream.print("Exception in thread \"" + Thread.currentThread().getName() + "\" ");
      thrown.getCause().printStackTrace(ERR.stream);
      return 1;
    }
  }

  /** A print stream whose close only flushes, as a tool closes its standard output at its end. */
  private static final class Unclosed extends PrintStream {
    private Unclosed(final OutputStream out) {
      super(out, AUTO_FLUSH, StandardCharsets.UTF_8);
    }

    @Override
    public void close() {
      flush();
    }
  }

  /** An output stream that forwards to the stream of the current run. */
  private static final class Routed extends OutputStream {
    /** The print stream hosted tools see, still open for the next run after a tool closes it. */
    private final PrintStream stream = new Unclosed(this);

    /** Where bytes go now; tool threads read it while the worker thread routes. */
    private final AtomicReference<OutputStream> target = new AtomicReference<>(nullOutputStream());

    private void route(final OutputStream next) {
      stream.flush();
      target.set(next);
    }

    @Override
    public void write(final int letter) throws IOException {
      target.get().write(letter);
    }

    @Override
    public void write(final byte[] bytes, final int offset, final int length) throws IOException {
      target.get().write(bytes, offset, length);
    }
  }
}
