package dx.quality.javac;

import static dx.quality.checktest.CheckTestSupport.expect;
import static dx.quality.checktest.CheckTestSupport.write;
import static dx.quality.checktest.CheckTestSupport.writeSrcjar;

import dx.quality.checktest.CheckTestSupport;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import javax.tools.ToolProvider;

/** Self-checking test for {@link JavacCheck}; exits non-zero on the first failed expectation. */
public final class JavacCheckTest {
  private JavacCheckTest() {}

  public static void main(String[] args) throws IOException {
    Path dir = Files.createTempDirectory("javac_check_test");
    clean(dir);
    strictFlags(dir);
    typeError(dir);
    werror(dir);
    unmatchedProcessorOption(dir);
    sourceTarget(dir);
    srcjar(dir);
    sorted(dir);
    errorProne(dir);
    System.out.println("ok");
  }

  private static void strictFlags(Path dir) throws IOException {
    CheckTestSupport.strictFlagsCheck(
        request -> {
          try {
            return JavacCheck.check(request);
          } catch (IOException err) {
            throw new IllegalStateException(err);
          }
        },
        "javacopt",
        dir,
        "java",
        "class Clean { int f() { return 1; } }\n",
        "import java.util.*;\nclass Dirty { List l = new ArrayList(); }\n",
        "compiler.warn.raw.class.use");
  }

  private static String errorProneCheck(Path source, String tier, boolean werror)
      throws IOException {
    List<String> request = new ArrayList<>();
    request.add("source=" + source);
    request.add("processorpath=" + runfile("ERROR_PRONE_JAR"));
    request.add("errorprone=" + runfile("ERROR_PRONE_" + tier));
    if (werror) {
      request.add("javacopt=-Werror");
    }
    return JavacCheck.check(request);
  }

  private static String runfile(String variable) {
    return Path.of(System.getenv("TEST_SRCDIR"), System.getenv(variable)).toString();
  }

  /** Error Prone: the standard tier fails real bugs only, the strict tier fails warnings too. */
  private static void errorProne(Path dir) throws IOException {
    Path clean =
        write(
            dir,
            "ep_clean/p/Clean.java",
            "package p;\nfinal class Clean {\n  int f() {\n    return 1;\n  }\n}\n");
    Path bug =
        write(
            dir,
            "ep_bug/p/Bug.java",
            "package p;\nfinal class Bug {\n  void f() {\n    \"s\".trim();\n  }\n}\n");
    Path style =
        write(
            dir,
            "ep_style/p/Style.java",
            "package p;\nfinal class Style {\n  void f(boolean b) {\n    if (b) return;\n  }\n}\n");
    for (String tier : List.of("STANDARD", "STRICT")) {
      boolean strict = tier.equals("STRICT");
      String log = errorProneCheck(clean, tier, strict);
      expect(log.contains("\"exit\":0"), tier + " Error Prone accepts clean code", log);
      expect(
          log.contains("\"diagnostics\":[]"), tier + " Error Prone is silent on clean code", log);
      log = errorProneCheck(bug, tier, strict);
      expect(log.contains("\"exit\":1"), tier + " Error Prone fails a real bug", log);
      expect(log.contains("ReturnValueIgnored"), tier + " reports the check name", log);
      log = errorProneCheck(style, tier, strict);
      expect(
          log.contains(strict ? "\"exit\":1" : "\"exit\":0"),
          tier + " Error Prone " + (strict ? "fails" : "ignores") + " a warning-level check",
          log);
      expect(
          log.contains("MissingBraces") == strict,
          tier + " reports the warning check only when strict",
          log);
    }
  }

  private static void clean(Path dir) throws IOException {
    Path a = write(dir, "clean/A.java", "class A { int f() { return 1; } }\n");
    String log = JavacCheck.check(List.of("source=" + a));
    expect(log.contains("\"exit\":0"), "clean exits 0", log);
    expect(log.contains("\"diagnostics\":[]"), "clean has no diagnostics", log);
  }

  private static void typeError(Path dir) throws IOException {
    Path a = write(dir, "err/B.java", "class B {\n  int f() { return \"s\"; }\n}\n");
    String log = JavacCheck.check(List.of("source=" + a));
    expect(log.contains("\"exit\":1"), "error exits 1", log);
    expect(log.contains("\"line\":2"), "error is on line 2", log);
    expect(log.contains("\"severity\":\"error\""), "severity error", log);
    expect(log.contains("compiler.err.prob.found.req"), "error code", log);
    expect(log.contains(a.toString().replace('\\', '/')), "file is the path javac received", log);
  }

  private static void werror(Path dir) throws IOException {
    Path a =
        write(dir, "werror/C.java", "import java.util.*;\nclass C { List l = new ArrayList(); }\n");
    String log =
        JavacCheck.check(List.of("source=" + a, "javacopt=-Xlint:all", "javacopt=-Werror"));
    expect(log.contains("\"exit\":1"), "werror exits 1", log);
    expect(log.contains("\"severity\":\"warning\""), "warning kept", log);
    expect(log.contains("compiler.err.warnings.and.werror"), "unlocated werror error", log);
  }

  private static void unmatchedProcessorOption(Path dir) throws IOException {
    Path processor =
        write(
            dir,
            "proc/src/p/Proc.java",
            "package p;\n"
                + "import java.util.Set;\n"
                + "import javax.annotation.processing.*;\n"
                + "import javax.lang.model.SourceVersion;\n"
                + "import javax.lang.model.element.TypeElement;\n"
                + "@SupportedAnnotationTypes(\"p.Marker\")\n"
                + "@SupportedOptions(\"p.option\")\n"
                + "public final class Proc extends AbstractProcessor {\n"
                + "  @Override public SourceVersion getSupportedSourceVersion() {\n"
                + "    return SourceVersion.latestSupported();\n"
                + "  }\n"
                + "  @Override public boolean process(\n"
                + "      Set<? extends TypeElement> annotations, RoundEnvironment round) {\n"
                + "    return false;\n"
                + "  }\n"
                + "}\n");
    Path classes = Files.createDirectories(dir.resolve("proc/classes"));
    int built =
        ToolProvider.getSystemJavaCompiler()
            .run(null, null, null, "-d", classes.toString(), processor.toString());
    expect(built == 0, "the test processor compiles", "");
    Path a = write(dir, "proc/F.java", "class F { int f() { return 1; } }\n");
    String log =
        JavacCheck.check(
            List.of(
                "source=" + a,
                "processorpath=" + classes,
                "processor=p.Proc",
                "javacopt=-Ap.option=",
                "javacopt=-Xlint:all",
                "javacopt=-Werror"));
    expect(log.contains("\"exit\":0"), "an unused processor option exits 0", log);
    expect(log.contains("\"diagnostics\":[]"), "an unused processor option is no finding", log);
  }

  private static void sourceTarget(Path dir) throws IOException {
    Path a = write(dir, "st/E.java", "class E { int f() { return 1; } }\n");
    String log =
        JavacCheck.check(
            List.of(
                "source=" + a,
                "javacopt=-source",
                "javacopt=17",
                "javacopt=-target",
                "javacopt=17"));
    expect(log.contains("\"exit\":0"), "-source/-target 17 exits 0", log);
  }

  private static void srcjar(Path dir) throws IOException {
    Path jar = writeSrcjar(dir, "p/D.java", "package p;\nclass D { void f() { missing(); } }\n");
    String log = JavacCheck.check(List.of("srcjar=" + jar));
    expect(log.contains("\"exit\":1"), "srcjar error exits 1", log);
    expect(log.contains("compiler.err.cant.resolve.location.args"), "srcjar error seen", log);
    expect(log.contains("gen.srcjar!/p/D.java"), "stable srcjar name", log);
    expect(!log.contains("srcjar0"), "no temp path leaks", log);
    expect(log.equals(JavacCheck.check(List.of("srcjar=" + jar))), "srcjar deterministic", log);
    Path tabs = write(dir, "tabs/T.java", "class T {\n\t\tint f() { return \"s\"; }\n}\n");
    String tabLog = JavacCheck.check(List.of("source=" + tabs));
    expect(tabLog.contains("\"column\":34"), "tab column is javac's expanded column", tabLog);
  }

  private static void sorted(Path dir) throws IOException {
    Path b = write(dir, "sorted/Z.java", "class Z { void f() { zz(); } }\n");
    Path a = write(dir, "sorted/A.java", "class A { void f() { aa(); } }\n");
    String log = JavacCheck.check(List.of("source=" + b, "source=" + a));
    expect(log.indexOf("sorted/A.java") < log.indexOf("sorted/Z.java"), "sorted by file", log);
    expect(
        log.equals(JavacCheck.check(List.of("source=" + a, "source=" + b))), "deterministic", log);
  }
}
