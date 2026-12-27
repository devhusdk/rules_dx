package dx.quality.host;

import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.util.concurrent.atomic.AtomicReference;

/** Entry methods {@link ToolHostTest} hosts to see which files a run leaves open. */
public final class FixtureFiles {
  /** The file the last run read, which nothing closes, as ktfmt closes none of its files. */
  private static final AtomicReference<FileInputStream> LAST_READ = new AtomicReference<>();

  private FixtureFiles() {}

  /** Prints whether the file the last run read is open, then reads the first byte of its own. */
  public static void unclosed(final String... args) throws IOException {
    System.out.print(isOpen(LAST_READ.getAndSet(opened(args[0], args[1]))));
    System.out.print((char) LAST_READ.get().read());
  }

  /** Opens and closes the file its argument names through a class that extends the stream. */
  public static void closed(final String... args) throws IOException {
    new Extended(args[0]).close();
  }

  private static boolean isOpen(final FileInputStream stream) throws IOException {
    return stream != null && stream.getFD().valid();
  }

  private static FileInputStream opened(final String how, final String name) throws IOException {
    return switch (how) {
      case "by name" -> new FileInputStream(name);
      case "by file" -> new FileInputStream(new File(name));
      default -> new Extended(name);
    };
  }

  /** A stream that says whether closing it closed its file. */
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
}
