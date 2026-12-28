package dx.junit;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Optional;

/** Lets Bazel fail a test that ends the JVM before its runner does. */
public final class PrematureExit {
  private PrematureExit() {}

  /** Creates the file that Bazel must not find after the test. */
  public static void arm() throws IOException {
    Optional<Path> file = file();
    if (file.isPresent()) {
      Files.write(file.get(), new byte[0]);
    }
  }

  /** Deletes the file once the tests have ended. */
  public static void disarm() throws IOException {
    Optional<Path> file = file();
    if (file.isPresent()) {
      Files.deleteIfExists(file.get());
    }
  }

  private static Optional<Path> file() {
    return Optional.ofNullable(System.getenv("TEST_PREMATURE_EXIT_FILE")).map(Path::of);
  }
}
