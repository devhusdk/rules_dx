package dx.junit;

import java.io.FileDescriptor;
import java.io.FileOutputStream;
import java.io.PrintStream;
import java.nio.charset.Charset;

/** Prints to a standard stream and leaves it open when a test closes this one. */
public final class OpenStream extends PrintStream {
  private OpenStream(FileDescriptor file) {
    super(new FileOutputStream(file), /* autoFlush= */ true, Charset.defaultCharset());
  }

  /** Keeps System.out and System.err open for the rest of the run, and returns System.out. */
  public static PrintStream keepStandardStreams() {
    PrintStream out = new OpenStream(FileDescriptor.out);
    System.setOut(out);
    System.setErr(new OpenStream(FileDescriptor.err));
    return out;
  }

  @Override
  public void close() {
    flush();
  }
}
