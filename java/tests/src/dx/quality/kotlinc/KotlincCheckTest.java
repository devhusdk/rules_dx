package dx.quality.kotlinc;

import static dx.quality.checktest.CheckTestSupport.EXIT_FAILED;
import static dx.quality.checktest.CheckTestSupport.EXIT_OK;
import static dx.quality.checktest.CheckTestSupport.NO_DIAGNOSTICS;
import static dx.quality.checktest.CheckTestSupport.expect;
import static dx.quality.checktest.CheckTestSupport.log;
import static dx.quality.checktest.CheckTestSupport.namesRelative;

import dx.quality.checktest.CheckTestSupport;
import dx.quality.checktest.CompilerChecks;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Set;
import java.util.zip.ZipEntry;
import java.util.zip.ZipOutputStream;

/** Tests the logs {@link KotlincCheck} wrote in build actions. */
public final class KotlincCheckTest {
  private KotlincCheckTest() {}

  /** Runs the program. */
  public static void main(final String[] args) throws IOException {
    clean();
    CompilerChecks.strictFlagsLogs(log("strict_clean"), log("strict_dirty"), "UNUSED_VARIABLE");
    typeError();
    werror();
    javaSource();
    friend();
    relocatedPackage();
    CheckTestSupport.ok();
  }

  private static void clean() throws IOException {
    final String log = log("clean");
    expect(log.contains(EXIT_OK), "clean exits 0", log);
    expect(log.contains(NO_DIAGNOSTICS), "clean has no diagnostics", log);
  }

  private static void typeError() throws IOException {
    final String log = log("type_error");
    expect(log.contains(EXIT_FAILED), "error exits 1", log);
    expect(namesRelative(log, "type_error", "B.kt"), "file is relative to the cwd", log);
    expect(log.contains("\"line\":2,\"column\":9"), "UTF-16 column, tab not expanded", log);
    expect(log.contains("\"severity\":\"error\""), "severity error", log);
    expect(log.contains("\"code\":\"RETURN_TYPE_MISMATCH\""), "internal diagnostic name", log);
    expect(
        log.indexOf("\"severity\":\"error\"") == log.lastIndexOf("\"severity\":\"error\""),
        "exactly one error",
        log);
  }

  private static void werror() throws IOException {
    final String log = log("werror");
    expect(log.contains(EXIT_FAILED), "werror exits 1", log);
    expect(log.contains("\"severity\":\"warning\""), "warning kept", log);
    expect(log.contains("\"code\":\"" + KotlincCheck.WERROR_CODE + "\""), "werror sentinel", log);
  }

  private static void javaSource() throws IOException {
    final String log = log("java_source");
    expect(log.contains(EXIT_OK), "java symbols resolve without a false error", log);
  }

  private static void friend() throws IOException {
    final String log = log("friend");
    expect(log.contains(EXIT_OK), "module and friend flags are accepted", log);
  }

  private static void relocatedPackage() throws IOException {
    final String jar =
        jar(
            "kotlin/test/junit/Annotations.class",
            "META-INF/kotlin-test_JUnit.kotlin_module",
            "\n\u000bkotlin.test");
    final List<String> found = UnnamedJars.relocated(List.of(jar), Set.of("kotlin.test"));
    expect(found.equals(List.of(jar)), "a relocated package is found", found.toString());
    final List<String> other = UnnamedJars.relocated(List.of(jar), Set.of("kotlin"));
    expect(other.isEmpty(), "a shorter package name is not the relocated one", other.toString());
    final List<String> own =
        UnnamedJars.relocated(List.of(jar), Set.of("kotlin.test", "kotlin.test.junit"));
    expect(own.equals(List.of(jar)), "naming its own package too changes nothing", own.toString());
  }

  private static String jar(final String type, final String module, final String body)
      throws IOException {
    final Path jar = Files.createTempFile("relocated", ".jar");
    try (ZipOutputStream out = new ZipOutputStream(Files.newOutputStream(jar))) {
      out.putNextEntry(new ZipEntry(type));
      out.putNextEntry(new ZipEntry(module));
      out.write(body.getBytes(StandardCharsets.UTF_8));
    }
    return jar.toString();
  }
}
