package launcher;

import java.io.FileDescriptor;
import java.io.FileOutputStream;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import java.util.List;

/** Prints what the launcher passed and exits with a code of its own. */
public final class App {
  /** An exit code that neither the launcher nor the JVM uses by itself. */
  private static final int EXIT_CODE = 7;

  private App() {}

  /** Runs the program. */
  public static void main(final String[] args) {
    try (PrintStream out =
        new PrintStream(
            new FileOutputStream(FileDescriptor.out),
            /* autoFlush= */ true,
            StandardCharsets.UTF_8)) {
      for (final String origin : List.of("attribute", "environment", "command")) {
        out.println(origin + "=" + System.getProperty("launcher." + origin));
      }
      out.println("manifest only=" + System.getenv("RUNFILES_MANIFEST_ONLY"));
      for (final String arg : args) {
        out.println(arg);
      }
    }
    System.exit(EXIT_CODE);
  }
}
