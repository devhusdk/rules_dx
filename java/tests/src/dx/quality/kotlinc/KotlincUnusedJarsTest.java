package dx.quality.kotlinc;

import static dx.quality.checktest.CheckTestSupport.EXIT_OK;
import static dx.quality.checktest.CheckTestSupport.SOURCE;
import static dx.quality.checktest.CheckTestSupport.compilerRequest;
import static dx.quality.checktest.CheckTestSupport.expect;
import static dx.quality.checktest.CheckTestSupport.with;
import static dx.quality.checktest.CheckTestSupport.write;

import dx.quality.checktest.CheckTestSupport;
import dx.quality.checktest.CompilerChecks;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

/** Tests which classpath jars a {@link KotlincCheck} worker reports as unused. */
public final class KotlincUnusedJarsTest {
  private KotlincUnusedJarsTest() {}

  /** Runs the program. */
  public static void main(final String[] args) throws IOException {
    final Path dir = Files.createTempDirectory("kotlinc_unused_jars_test");
    final List<String> compiler =
        compilerRequest(List.of(args), part -> part.endsWith("kotlin-stdlib.jar"));
    jarsOfUnnamedPackagesAreReported(dir, compiler);
    CheckTestSupport.ok();
  }

  private static void jarsOfUnnamedPackagesAreReported(final Path dir, final List<String> compiler)
      throws IOException {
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
