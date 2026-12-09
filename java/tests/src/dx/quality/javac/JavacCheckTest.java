package dx.quality.javac;

import static dx.quality.checktest.CheckTestSupport.EXIT_FAILED;
import static dx.quality.checktest.CheckTestSupport.EXIT_OK;
import static dx.quality.checktest.CheckTestSupport.NO_DIAGNOSTICS;
import static dx.quality.checktest.CheckTestSupport.SOURCE;
import static dx.quality.checktest.CheckTestSupport.expect;
import static dx.quality.checktest.CheckTestSupport.write;
import static dx.quality.checktest.CheckTestSupport.writeSrcjar;

import dx.quality.checktest.CheckTestSupport;
import dx.quality.checktest.CompilerChecks;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import javax.tools.ToolProvider;

/** Self-checking test for {@link JavacCheck}; exits non-zero on the first failed expectation. */
public final class JavacCheckTest {
  private JavacCheckTest() {}

  /** Runs the program. */
  public static void main(final String[] args) throws IOException {
    final Path dir = Files.createTempDirectory("javac_check_test");
    CheckTestSupport.runShard(
        () -> clean(dir),
        () -> strictFlags(dir),
        () -> typeError(dir),
        () -> werror(dir),
        () -> unmatchedProcessorOption(dir),
        () -> sourceTarget(dir),
        () -> srcjar(dir),
        () -> sorted(dir),
        () -> JavacErrorProneCases.errorProne(dir),
        () -> JavacErrorProneCases.errorProneLibraryCheck(dir),
        () -> JavacErrorProneCases.errorProneConsumerFlags(dir),
        () -> JavacErrorProneCases.errorProneMockitoFinals(dir),
        () -> JavacErrorProneCases.errorProneDataflowCheck(dir),
        JavacErrorProneCases::errorProneConfigAccountsForEveryCheck,
        () -> JavacErrorProneCases.errorProneBeforeConsumerProcessors(dir));
    CheckTestSupport.ok();
  }

  private static void strictFlags(final Path dir) throws IOException {
    CompilerChecks.strictFlagsCheck(
        JavacCheck::check,
        "javacopt",
        dir,
        "java",
        "class Clean { int f() { return 1; } }\n",
        "import java.util.*;\nclass Dirty { List l = new ArrayList(); }\n",
        "compiler.warn.raw.class.use");
  }

  private static void clean(final Path dir) throws IOException {
    final Path source = write(dir, "clean/A.java", "class A { int f() { return 1; } }\n");
    final String log = JavacCheck.check(List.of(SOURCE + source));
    expect(log.contains(EXIT_OK), "clean exits 0", log);
    expect(log.contains(NO_DIAGNOSTICS), "clean has no diagnostics", log);
  }

  private static void typeError(final Path dir) throws IOException {
    final Path source = write(dir, "err/B.java", "class B {\n  int f() { return \"s\"; }\n}\n");
    final String log = JavacCheck.check(List.of(SOURCE + source));
    expect(log.contains(EXIT_FAILED), "error exits 1", log);
    expect(log.contains("\"line\":2"), "error is on line 2", log);
    expect(log.contains("\"severity\":\"error\""), "severity error", log);
    expect(log.contains("compiler.err.prob.found.req"), "error code", log);
    expect(
        log.contains(source.toString().replace('\\', '/')), "file is the path javac received", log);
  }

  private static void werror(final Path dir) throws IOException {
    final Path source =
        write(dir, "werror/C.java", "import java.util.*;\nclass C { List l = new ArrayList(); }\n");
    final String log =
        JavacCheck.check(List.of(SOURCE + source, "javacopt=-Xlint:all", "javacopt=-Werror"));
    expect(log.contains(EXIT_FAILED), "werror exits 1", log);
    expect(log.contains("\"severity\":\"warning\""), "warning kept", log);
    expect(log.contains("compiler.err.warnings.and.werror"), "unlocated werror error", log);
  }

  private static void unmatchedProcessorOption(final Path dir) throws IOException {
    final Path processor =
        write(
            dir,
            "proc/src/p/Proc.java",
            """
            package p;
            import java.util.Set;
            import javax.annotation.processing.*;
            import javax.lang.model.SourceVersion;
            import javax.lang.model.element.TypeElement;
            @SupportedAnnotationTypes("p.Marker")
            @SupportedOptions("p.option")
            public final class Proc extends AbstractProcessor {
              @Override public SourceVersion getSupportedSourceVersion() {
                return SourceVersion.latestSupported();
              }
              @Override public boolean process(
                  Set<? extends TypeElement> annotations, RoundEnvironment round) {
                return false;
              }
            }
            """);
    final Path classes = Files.createDirectories(dir.resolve("proc/classes"));
    final int built =
        ToolProvider.getSystemJavaCompiler()
            .run(null, null, null, "-d", classes.toString(), processor.toString());
    expect(built == 0, "the test processor compiles", "");
    final Path source = write(dir, "proc/F.java", "class F { int f() { return 1; } }\n");
    final String log =
        JavacCheck.check(
            List.of(
                SOURCE + source,
                "processorpath=" + classes,
                "processor=p.Proc",
                "javacopt=-Ap.option=",
                "javacopt=-Xlint:all",
                "javacopt=-Werror"));
    expect(log.contains(EXIT_OK), "an unused processor option exits 0", log);
    expect(log.contains(NO_DIAGNOSTICS), "an unused processor option is no finding", log);
  }

  private static void sourceTarget(final Path dir) throws IOException {
    final Path source = write(dir, "st/E.java", "class E { int f() { return 1; } }\n");
    final String log =
        JavacCheck.check(
            List.of(
                SOURCE + source,
                "javacopt=-source",
                "javacopt=17",
                "javacopt=-target",
                "javacopt=17"));
    expect(log.contains(EXIT_OK), "-source/-target 17 exits 0", log);
  }

  private static void srcjar(final Path dir) throws IOException {
    final Path jar =
        writeSrcjar(dir, "p/D.java", "package p;\nclass D { void f() { missing(); } }\n");
    final String log = JavacCheck.check(List.of("srcjar=" + jar));
    expect(log.contains(EXIT_FAILED), "srcjar error exits 1", log);
    expect(log.contains("compiler.err.cant.resolve.location.args"), "srcjar error seen", log);
    expect(log.contains("gen.srcjar!/p/D.java"), "stable srcjar name", log);
    expect(!log.contains("srcjar0"), "no temp path leaks", log);
    expect(log.equals(JavacCheck.check(List.of("srcjar=" + jar))), "srcjar deterministic", log);
    final Path tabs = write(dir, "tabs/T.java", "class T {\n\t\tint f() { return \"s\"; }\n}\n");
    final String tabLog = JavacCheck.check(List.of(SOURCE + tabs));
    expect(tabLog.contains("\"column\":34"), "tab column is javac's expanded column", tabLog);
  }

  private static void sorted(final Path dir) throws IOException {
    final Path zSource = write(dir, "sorted/Z.java", "class Z { void f() { zz(); } }\n");
    final Path aSource = write(dir, "sorted/A.java", "class A { void f() { aa(); } }\n");
    final String log = JavacCheck.check(List.of(SOURCE + zSource, SOURCE + aSource));
    expect(log.indexOf("sorted/A.java") < log.indexOf("sorted/Z.java"), "sorted by file", log);
    expect(
        log.equals(JavacCheck.check(List.of(SOURCE + aSource, SOURCE + zSource))),
        "deterministic",
        log);
  }
}
