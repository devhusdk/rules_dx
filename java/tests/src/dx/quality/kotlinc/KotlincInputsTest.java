package dx.quality.kotlinc;

import static dx.quality.checktest.CheckTestSupport.EXIT_OK;
import static dx.quality.checktest.CheckTestSupport.SOURCE;
import static dx.quality.checktest.CheckTestSupport.expect;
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

/** Tests what a {@link KotlincCheck} worker keeps open and reports of its inputs. */
public final class KotlincInputsTest {
  private KotlincInputsTest() {}

  /** Runs the program. */
  public static void main(final String[] args) throws IOException {
    final Path dir = Files.createTempDirectory("kotlinc_inputs_test");
    final List<String> compiler =
        compilerRequest(List.of(args), part -> part.endsWith("kotlin-stdlib.jar"));
    inputsAreReleased(dir, compiler);
    jarsOfUnnamedPackagesAreReported(dir, compiler);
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

  private static void jarsOfUnnamedPackagesAreReported(
      final Path dir, final List<String> compiler) throws IOException {
    final String jar = CompilerChecks.runfile("ALLOPEN_JAR");
    final Path naming =
        write(
            dir.resolve("naming"),
            "Named.kt",
            "import org.jetbrains.kotlin.allopen.*\nval id = AllOpenPluginNames.PLUGIN_ID\n");
    final Path silent = write(dir.resolve("silent"), "Silent.kt", "val id = 1\n");
    final String named =
        KotlincCheck.check(with(List.of(SOURCE + naming, "classpath=" + jar), compiler));
    expect(named.contains(EXIT_OK), "the naming source compiles", named);
    expect(!named.contains("allopen"), "a jar whose package is named is not listed", named);
    final String unnamed =
        KotlincCheck.check(with(List.of(SOURCE + silent, "classpath=" + jar), compiler));
    expect(unnamed.contains("allopen"), "a jar no source names is listed", unnamed);
  }
}
