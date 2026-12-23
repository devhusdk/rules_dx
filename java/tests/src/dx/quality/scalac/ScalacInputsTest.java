package dx.quality.scalac;

import static dx.quality.checktest.CheckTestSupport.compilerRequest;

import dx.quality.checktest.CheckTestSupport;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

/** Tests what a {@link ScalacCheck} worker does with the inputs of Scala 2 requests. */
public final class ScalacInputsTest {
  /** A macro, whose implementation the compiler loads from the classpath. */
  private static final String MACRO =
      """
      package macros
      import scala.language.experimental.macros
      import scala.reflect.macros.blackbox.Context
      object Hello {
        def hello: String = macro impl
        def impl(c: Context): c.Tree = { import c.universe._; Literal(Constant("hi")) }
      }
      """;

  private ScalacInputsTest() {}

  /** Runs the program. */
  public static void main(final String[] args) throws IOException {
    final List<String> jars =
        compilerRequest(
            List.of(args),
            part -> part.contains("scala-library") || part.contains("scala_library"));
    final Path dir = Files.createTempDirectory("scala_inputs_test");
    ScalacInputsCases.dependenciesAreMatched(dir, jars, "scala.tools.nsc.Main", MACRO);
    ScalacInputsCases.bogusWartFails(dir, jars);
    CheckTestSupport.ok();
  }
}
