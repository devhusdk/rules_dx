package dx.quality.javac;

import static dx.quality.checktest.CheckTestSupport.SOURCE;
import static dx.quality.checktest.CheckTestSupport.write;
import static dx.quality.checktest.CompilerChecks.runfile;

import dx.quality.checktest.CheckTestSupport;
import dx.quality.checktest.HeldInputs;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

/** Tests which inputs a {@link JavacCheck} worker keeps open. */
public final class JavacInputsTest {
  private JavacInputsTest() {}

  /** Runs the program. */
  public static void main(final String[] args) throws IOException {
    final Path held = Files.createTempDirectory("javac_inputs_test").resolve("held");
    HeldInputs.releasedBy(
        JavacCheck::check,
        held,
        List.of(
            SOURCE + write(held, "p/Held.java", "package p;\nfinal class Held {}\n"),
            "errorpronepath=" + runfile("ERROR_PRONE_JAR"),
            "errorpronepath=" + runfile("ERROR_PRONE_DATAFLOW_JAR"),
            "errorprone=" + runfile("ERROR_PRONE_CONFIG")));
    CheckTestSupport.ok();
  }
}
