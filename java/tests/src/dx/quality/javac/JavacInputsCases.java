package dx.quality.javac;

import static dx.quality.checktest.CheckTestSupport.SOURCE;
import static dx.quality.checktest.CheckTestSupport.write;
import static dx.quality.checktest.CompilerChecks.runfile;

import dx.quality.checktest.HeldInputs;
import java.io.IOException;
import java.nio.file.Path;
import java.util.List;

/** The case for the inputs a javac worker must not keep open. */
final class JavacInputsCases {
  private JavacInputsCases() {}

  static void inputsAreReleased(final Path dir) throws IOException {
    final Path held = dir.resolve("held");
    HeldInputs.releasedBy(
        JavacCheck::check,
        held,
        List.of(
            SOURCE + write(held, "p/Held.java", "package p;\nfinal class Held {}\n"),
            "processorpath=" + runfile("ERROR_PRONE_JAR"),
            "processorpath=" + runfile("ERROR_PRONE_DATAFLOW_JAR"),
            "errorprone=" + runfile("ERROR_PRONE_CONFIG")));
  }
}
