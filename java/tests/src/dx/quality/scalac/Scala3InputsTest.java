package dx.quality.scalac;

import static dx.quality.checktest.CheckTestSupport.compilerRequest;

import dx.quality.checktest.CheckTestSupport;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

/** Tests what a {@link ScalacCheck} worker does with the inputs of Scala 3 requests. */
public final class Scala3InputsTest {
  private Scala3InputsTest() {}

  /** Runs the program. */
  public static void main(final String[] args) throws IOException {
    final List<String> jars =
        compilerRequest(
            List.of(args),
            part -> part.contains("scala-library") || part.contains("scala3-library"));
    final Path dir = Files.createTempDirectory("scala_inputs_test");
    ScalacInputsCases.inputsAreReleased(dir, jars, List.of());
    CheckTestSupport.ok();
  }
}
