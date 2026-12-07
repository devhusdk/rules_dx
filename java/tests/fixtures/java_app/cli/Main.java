package cli;

import java.io.FileDescriptor;
import java.io.FileOutputStream;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import java.util.List;

/** Entry point for the invoice command. */
public final class Main {
  private Main() {}

  /** Runs the command and exits with its code. */
  public static void main(final String[] args) {
    System.exit(
        Cli.run(
            List.of(args),
            System.getenv(),
            stream(FileDescriptor.out),
            stream(FileDescriptor.err)));
  }

  private static PrintStream stream(final FileDescriptor descriptor) {
    final boolean autoFlush = true;
    return new PrintStream(new FileOutputStream(descriptor), autoFlush, StandardCharsets.UTF_8);
  }
}
