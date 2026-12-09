package exec_java_level;

import java.io.FileDescriptor;
import java.io.FileOutputStream;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import java.util.stream.Stream;

/** Prints a list on standard output to prove the configured Java level. */
public final class Probe {
  private Probe() {}

  /** Runs the probe. */
  public static void main(String[] args) {
    try (PrintStream out =
        new PrintStream(
            new FileOutputStream(FileDescriptor.out),
            /* autoFlush= */ true,
            StandardCharsets.UTF_8)) {
      out.println(Stream.of("a", "b").toList());
    }
  }
}
