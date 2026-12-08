package conformance;

import com.google.devtools.build.runfiles.Runfiles;
import java.io.FileDescriptor;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Paths;

/** The RunfilesMain fixture. */
public final class RunfilesMain {
  private RunfilesMain() {}

  /** Runs the program. */
  public static void main(final String[] args) throws IOException {
    final Runfiles runfiles = Runfiles.preload().withSourceRepository("");
    final String path = runfiles.rlocation(args[0]);
    try (PrintStream out =
        new PrintStream(
            new FileOutputStream(FileDescriptor.out),
            /* autoFlush= */ true,
            StandardCharsets.UTF_8)) {
      out.print(new String(Files.readAllBytes(Paths.get(path)), StandardCharsets.UTF_8));
    }
  }
}
