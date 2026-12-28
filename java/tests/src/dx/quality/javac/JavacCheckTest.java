package dx.quality.javac;

import static dx.quality.checktest.CheckTestSupport.EXIT_FAILED;
import static dx.quality.checktest.CheckTestSupport.EXIT_OK;
import static dx.quality.checktest.CheckTestSupport.NO_DIAGNOSTICS;
import static dx.quality.checktest.CheckTestSupport.expect;
import static dx.quality.checktest.CheckTestSupport.log;
import static dx.quality.checktest.CheckTestSupport.namesRelative;

import dx.quality.checktest.CheckTestSupport;
import dx.quality.checktest.CompilerChecks;
import java.io.IOException;

/** Tests the logs {@code JavacCheck} wrote in build actions. */
public final class JavacCheckTest {
  private JavacCheckTest() {}

  /** Runs the program. */
  public static void main(final String[] args) throws IOException {
    clean();
    CompilerChecks.strictFlagsLogs(
        log("strict_clean"), log("strict_dirty"), "compiler.warn.raw.class.use");
    module();
    typeError();
    werror();
    unmatchedProcessorOption();
    sourceTarget();
    srcjar();
    sorted();
    JavacErrorProneCases.acceptsCleanCode();
    JavacErrorProneCases.acceptsRelease();
    JavacErrorProneCases.findings();
    JavacErrorProneCases.consumerEnabled();
    JavacErrorProneCases.consumerOff();
    JavacErrorProneCases.configAccountsForEveryCheck();
    CheckTestSupport.ok();
  }

  private static void clean() throws IOException {
    final String log = log("clean");
    expect(log.contains(EXIT_OK), "clean exits 0", log);
    expect(log.contains(NO_DIAGNOSTICS), "clean has no diagnostics", log);
  }

  private static void module() throws IOException {
    final String log = log("module");
    expect(log.contains(EXIT_OK), "a module finds the modules it requires", log);
    expect(log.contains(NO_DIAGNOSTICS), "a module has no diagnostics", log);
  }

  private static void typeError() throws IOException {
    final String log = log("type_error");
    expect(log.contains(EXIT_FAILED), "error exits 1", log);
    expect(log.contains("\"line\":2"), "error is on line 2", log);
    expect(log.contains("\"severity\":\"error\""), "severity error", log);
    expect(log.contains("compiler.err.prob.found.req"), "error code", log);
    expect(namesRelative(log, "type_error", "B.java"), "file is the path javac received", log);
  }

  private static void werror() throws IOException {
    final String log = log("werror");
    expect(log.contains(EXIT_FAILED), "werror exits 1", log);
    expect(log.contains("\"severity\":\"warning\""), "warning kept", log);
    expect(log.contains("compiler.err.warnings.and.werror"), "unlocated werror error", log);
  }

  private static void unmatchedProcessorOption() throws IOException {
    final String log = log("processor_option");
    expect(log.contains(EXIT_OK), "an unused processor option exits 0", log);
    expect(log.contains(NO_DIAGNOSTICS), "an unused processor option is no finding", log);
  }

  private static void sourceTarget() throws IOException {
    final String log = log("source_target");
    expect(log.contains(EXIT_OK), "-source/-target 17 exits 0", log);
  }

  private static void srcjar() throws IOException {
    final String log = log("srcjar");
    expect(log.contains(EXIT_FAILED), "srcjar error exits 1", log);
    expect(log.contains("compiler.err.cant.resolve.location.args"), "srcjar error seen", log);
    expect(log.contains("gen.srcjar!/p/D.java"), "stable srcjar name", log);
    expect(!log.contains("srcjar0"), "no temp path leaks", log);
    expect(log.equals(log("srcjar_again")), "srcjar deterministic", log);
    final String tabs = log("tabs");
    expect(tabs.contains("\"column\":34"), "tab column is javac's expanded column", tabs);
  }

  private static void sorted() throws IOException {
    final String log = log("sorted_reversed");
    final int first = log.indexOf("sorted_reversed/A.java");
    expect(first >= 0, "the first file is reported", log);
    expect(first < log.indexOf("sorted_reversed/Z.java"), "sorted by file", log);
    expect(
        log.replace("/sorted_reversed/", "/sorted/").equals(log("sorted")), "deterministic", log);
  }
}
