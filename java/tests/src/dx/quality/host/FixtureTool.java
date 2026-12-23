package dx.quality.host;

import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.PrintStream;
import java.net.URL;
import java.net.URLClassLoader;
import java.util.List;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.FutureTask;
import java.util.concurrent.atomic.AtomicReference;
import java.util.jar.JarFile;
import java.util.logging.Level;
import java.util.logging.Logger;
import java.util.stream.Stream;
import java.util.zip.ZipFile;

/** Entry methods {@link ToolHostTest} hosts the way it hosts PMD and google-java-format. */
public final class FixtureTool {
  /** The standard error the first run saw, kept the way some loggers keep it. */
  private static final AtomicReference<PrintStream> FIRST_ERR = new AtomicReference<>();

  /** The root logger, held so that the level a run sets on it is the one the next run sees. */
  private static final Logger ROOT = Logger.getLogger("");

  /** The file the last run read, which nothing closes, as ktfmt closes none of its files. */
  private static final AtomicReference<FileInputStream> UNCLOSED = new AtomicReference<>();

  /** The archives the last run read and the loader it loaded from, which nothing closes. */
  private static final AtomicReference<Archives> ARCHIVES = new AtomicReference<>();

  private FixtureTool() {}

  static int exit(final String... args) {
    System.out.print(String.join(" ", args));
    System.err.print("err");
    return Integer.parseInt(args[0]);
  }

  /** Prints a number too wide for one constant pool entry, then exits before its last line. */
  public static void main(final String... args) {
    System.out.print(Long.MAX_VALUE);
    System.exit(Integer.parseInt(args[0]));
    System.out.print("after the exit");
  }

  /** Throws when asked to, else prints nothing. */
  public static void fail(final String... args) {
    if (args.length > 0) {
      throw new IllegalStateException(args[0]);
    }
  }

  /** Prints whether the file the last run read is open, then reads the first byte of its own. */
  public static void unclosed(final String... args) throws IOException {
    final FileInputStream last = UNCLOSED.getAndSet(opened(args[0], args[1]));
    System.out.print(last != null && last.getFD().valid());
    System.out.print((char) UNCLOSED.get().read());
  }

  /** Prints which archives the last run opened are still open, then how many its own read. */
  public static void archives(final String... args) throws IOException {
    final File jar = new File(args[0]);
    final Archives last =
        ARCHIVES.getAndSet(
            new Archives(
                new ZipFile(jar),
                new JarFile(jar),
                new URLClassLoader(new URL[] {jar.toURI().toURL()}, null)));
    System.out.print((last == null ? List.of() : last.open()) + " " + ARCHIVES.get().open().size());
  }

  private record Archives(ZipFile zip, JarFile jar, URLClassLoader loader) {
    /** The kinds that still read. */
    private List<String> open() {
      return Stream.of(
              reads(zip) ? "zip" : "",
              reads(jar) ? "jar" : "",
              loader.findResource("dx/quality/host/FixtureTool.class") == null ? "" : "loader")
          .filter(kind -> !kind.isEmpty())
          .toList();
    }

    private static boolean reads(final ZipFile file) {
      try {
        return file.size() > 0;
      } catch (IllegalStateException err) {
        return false;
      }
    }
  }

  /** Opens and closes the file its argument names through a class that extends the stream. */
  public static void closed(final String... args) throws IOException {
    new Extended(args[0]).close();
  }

  private static FileInputStream opened(final String how, final String name) throws IOException {
    return switch (how) {
      case "by name" -> new FileInputStream(name);
      case "by file" -> new FileInputStream(new File(name));
      default -> new Extended(name);
    };
  }

  private static final class Extended extends FileInputStream {
    Extended(final String name) throws IOException {
      super(name);
    }

    /** Prints whether the file is still open once the stream closed it. */
    @Override
    public void close() throws IOException {
      super.close();
      System.out.print(getFD().valid());
    }
  }

  /** Writes its argument to the standard error the first run saw. */
  public static void kept(final String... args) {
    FIRST_ERR.compareAndSet(null, System.err);
    FIRST_ERR.get().print(args[0]);
  }

  /** Prints its argument and closes standard output, as SpotBugs does. */
  public static void closing(final String... args) {
    System.out.print(args[0]);
    System.out.close();
  }

  /** Prints the directory it runs in. */
  public static void located(final String... args) {
    System.out.print(System.getProperty("user.dir") + String.join(" ", args));
  }

  /** Ends the process that called the tool, then never returns. */
  public static void hang(final String... args) throws InterruptedException {
    ProcessHandle.current().children().forEach(ProcessHandle::destroyForcibly);
    new CountDownLatch(args.length + 1).await();
  }

  /** Runs out of memory in a static initializer and ends as if nothing happened. */
  public static void exhausted(final String... args) {
    new FutureTask<>(() -> Rows.ALL.length + args.length).run();
  }

  /** A class that needs more memory than any JVM gives one array. */
  private static final class Rows {
    /** The array that does not fit. */
    private static final long[] ALL = new long[Integer.MAX_VALUE];
  }

  /** Prints the property it then sets, logs a warning, then turns logging off. */
  public static void leaky(final String... args) {
    System.out.print(System.getProperty("dx.fixture", "unset"));
    System.setProperty("dx.fixture", args[0]);
    ROOT.warning("warned");
    ROOT.setLevel(Level.OFF);
  }
}
