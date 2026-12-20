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
import java.nio.charset.StandardCharsets;
import java.util.List;
import java.util.Properties;
import java.util.concurrent.atomic.AtomicReference;
import java.util.logging.LogManager;

/**
 * A JVM tool run in this process: a static {@code String[]} entry method, loaded from the tool's
 * classpath by a class loader kept for later runs.
 *
 * <p>A run sees what a fresh JVM would: its own standard streams, the system properties and the
 * default logging setup. Tools that keep a standard stream from an earlier run still write to the
 * current one, and between runs both standard streams discard, so a tool thread that outlives its
 * run writes nowhere.
 */
public final class HostedTool {
  /** Whether the hosted print streams flush on every line. */
  private static final boolean AUTO_FLUSH = true;

  /** Whether loading the entry class runs its static initializers, as a fresh JVM's launch does. */
  private static final boolean INITIALIZE = true;

  /**
   * {@link MethodHandle#invokeWithArguments(Object...)}, called reflectively so that whatever the
   * entry throws arrives wrapped in an {@link InvocationTargetException}.
   */
  private static final Method INVOKE_WITH_ARGUMENTS;

  /** Standard output as every hosted run sees it. */
  private static final Routed OUT = new Routed();

  /** Standard error as every hosted run sees it. */
  private static final Routed ERR = new Routed();

  static {
    try {
      INVOKE_WITH_ARGUMENTS = MethodHandle.class.getMethod("invokeWithArguments", Object[].class);
    } catch (NoSuchMethodException err) {
      throw new ExceptionInInitializerError(err);
    }
  }

  /** The class that declares the entry method. */
  private final String owner;

  /** The entry method's name. */
  private final String method;

  /** The tool's jars. */
  private final List<String> classpath;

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
   * Runs the tool on {@code args} with {@code stdout} and {@code stderr} as its standard streams
   * and returns its exit code: an int entry's result, else 0, and 1 with the trace on standard
   * error for a throw, as from a fresh JVM.
   */
  public int run(final List<String> args, final OutputStream stdout, final OutputStream stderr)
      throws IOException {
    final Properties savedProperties = (Properties) System.getProperties().clone();
    OUT.route(stdout);
    ERR.route(stderr);
    System.setOut(OUT.stream);
    System.setErr(ERR.stream);
    try {
      LogManager.getLogManager().readConfiguration();
      return CompilerLoader.within(classpath, loader -> invoke(loader, args));
    } catch (ReflectiveOperationException err) {
      throw new IOException("cannot run " + owner + "." + method, err);
    } finally {
      OUT.route(OutputStream.nullOutputStream());
      ERR.route(OutputStream.nullOutputStream());
      System.setProperties(savedProperties);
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
