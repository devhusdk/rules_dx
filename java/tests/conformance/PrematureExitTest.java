package conformance;

import static org.junit.Assert.assertEquals;

import com.google.devtools.build.runfiles.Runfiles;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import org.junit.Rule;
import org.junit.Test;
import org.junit.rules.TemporaryFolder;

/** Checks which tests leave the file behind that makes Bazel fail them. */
public final class PrematureExitTest {
  /** Holds the file and the output of the test that runs. */
  @Rule public final TemporaryFolder folder = new TemporaryFolder();

  /** A test that ends the JVM leaves the file. */
  @Test
  public void exitLeavesTheFile() throws IOException, InterruptedException {
    assertEquals("exit 0, file left", run("EXITING_TEST"));
  }

  /** A test that fails does not leave the file. */
  @Test
  public void failureDeletesTheFile() throws IOException, InterruptedException {
    assertEquals("exit 1, file deleted", run("FAILING_TEST"));
  }

  private String run(String variable) throws IOException, InterruptedException {
    Path file = folder.getRoot().toPath().resolve("exited_prematurely");
    ProcessBuilder builder =
        new ProcessBuilder(Runfiles.preload().unmapped().rlocation(System.getenv(variable)));
    builder.environment().put("TEST_PREMATURE_EXIT_FILE", file.toString());
    builder.environment().remove("XML_OUTPUT_FILE");
    int status = builder.inheritIO().start().waitFor();
    return "exit " + status + ", file " + (Files.exists(file) ? "left" : "deleted");
  }
}
