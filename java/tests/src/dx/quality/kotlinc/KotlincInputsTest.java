package dx.quality.kotlinc;

import static dx.quality.checktest.CheckTestSupport.SOURCE;
import static dx.quality.checktest.CheckTestSupport.compilerRequest;
import static dx.quality.checktest.CheckTestSupport.with;
import static dx.quality.checktest.CheckTestSupport.write;

import dx.quality.checktest.CheckTestSupport;
import dx.quality.checktest.CompilerChecks;
import dx.quality.checktest.HeldInputs;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

/** Tests what a {@link KotlincCheck} worker keeps open of its inputs. */
public final class KotlincInputsTest {
  private KotlincInputsTest() {}

  /** Runs the program. */
  public static void main(final String[] args) throws IOException {
    final Path dir = Files.createTempDirectory("kotlinc_inputs_test");
    final List<String> compiler =
        compilerRequest(List.of(args), part -> part.endsWith("kotlin-stdlib.jar"));
    inputsAreReleased(dir, compiler);
    CheckTestSupport.ok();
  }

  private static void inputsAreReleased(final Path dir, final List<String> compiler)
      throws IOException {
    final Path held = dir.resolve("held");
    final Path source =
        write(
            held,
            "Held.kt",
            """
            annotation class Open
            @Open class Held
            class Kept : Held()
            val used = org.jetbrains.kotlin.allopen.AllOpenPluginNames.PLUGIN_ID
            """);
    HeldInputs.releasedBy(
        KotlincCheck::check,
        held,
        with(
            List.of(
                SOURCE + source,
                "classpath=" + CompilerChecks.runfile("ALLOPEN_JAR"),
                "plugin=" + CompilerChecks.runfile("ALLOPEN_JAR"),
                "pluginopt=plugin:org.jetbrains.kotlin.allopen:annotation=Open"),
            compiler));
  }
}
