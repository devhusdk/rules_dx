package dx.quality.scalac;

import static dx.quality.checktest.CheckTestSupport.compilerRequest;

import dx.quality.checktest.CheckTestSupport;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

/** Tests what a {@link ScalacCheck} worker does with the inputs of Scala 3 requests. */
public final class Scala3InputsTest {
  /** A macro, whose implementation the compiler loads from the classpath. */
  private static final String MACRO =
      """
      package macros
      import scala.quoted.*
      object Hello:
        inline def hello: String = ${ impl }
        def impl(using Quotes): Expr[String] = Expr("hi")
      """;

  private Scala3InputsTest() {}

  /** Runs the program. */
  public static void main(final String[] args) throws IOException {
    final List<String> jars =
        compilerRequest(
            List.of(args),
            part -> part.contains("scala-library") || part.contains("scala3-library"));
    final Path dir = Files.createTempDirectory("scala_inputs_test");
    ScalacInputsCases.inputsAreReleased(dir, jars, "dotty.tools.dotc.Main", MACRO, List.of());
    ScalacInputsCases.bogusWartFails(dir, jars);
    CheckTestSupport.ok();
  }
}
