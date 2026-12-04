package dx.quality.javac;

import static dx.quality.checktest.CheckTestSupport.expect;
import static dx.quality.checktest.CheckTestSupport.write;
import static dx.quality.checktest.CheckTestSupport.writeSrcjar;

import dx.quality.checktest.CheckTestSupport;
import java.io.IOException;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Set;
import java.util.TreeSet;
import java.util.jar.JarEntry;
import java.util.jar.JarOutputStream;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import javax.tools.ToolProvider;

/** Self-checking test for {@link JavacCheck}; exits non-zero on the first failed expectation. */
public final class JavacCheckTest {
  private JavacCheckTest() {}

  public static void main(String[] args) throws Exception {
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
    errorProneConsumerFlags(dir);
    errorProneDataflowCheck(dir);
    errorProneStrictAccountsForEveryCheck();
    errorProneBeforeConsumerProcessors(dir);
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
    return errorProneCheck(source, tier, werror, List.of());
  }

  private static String errorProneCheck(
      Path source, String tier, boolean werror, List<String> javacopts) throws IOException {
    List<String> request = new ArrayList<>();
    request.add("source=" + source);
    for (String option : javacopts) {
      request.add("javacopt=" + option);
    }
    request.add("processorpath=" + runfile("ERROR_PRONE_JAR"));
    request.add("processorpath=" + runfile("ERROR_PRONE_DATAFLOW_JAR"));
    request.add("errorprone=" + runfile("ERROR_PRONE_" + tier));
    if (werror) {
      request.add("javacopt=-Werror");
    }
    return JavacCheck.check(request);
  }

  private static String runfile(String variable) {
    return Path.of(System.getenv("TEST_SRCDIR"), System.getenv(variable)).toString();
  }

  /** Error Prone: standard is the tool default, strict fails warnings too. */
  private static void errorProne(Path dir) throws Exception {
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
    Path defaultWarning =
        write(
            dir,
            "ep_default_warning/p/Same.java",
            "package p;\nfinal class Same {\n  boolean f(String a, String b) {\n    return a == b;\n  }\n}\n");
    for (String tier : List.of("STANDARD", "STRICT")) {
      boolean strict = tier.equals("STRICT");
      String warned = errorProneCheck(defaultWarning, tier, false);
      expect(
          warned.contains("StringEquality"),
          tier + " reports a check that is a warning by default",
          warned);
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

  private static void errorProneConsumerFlags(Path dir) throws IOException {
    Path style =
        write(
            dir,
            "ep_off/p/Style.java",
            "package p;\nfinal class Style {\n  void f(boolean b) {\n    if (b) return;\n  }\n}\n");
    String log = errorProneCheck(style, "STRICT", true, List.of("-Xep:MissingBraces:OFF"));
    expect(log.contains("\"exit\":0"), "a consumer -Xep:Check:OFF is respected", log);
    log = errorProneCheck(style, "STANDARD", true, List.of("-Xep:MissingBraces:ERROR"));
    expect(log.contains("\"exit\":1"), "a consumer -Xep:Check:ERROR is respected", log);
  }

  /** A dataflow-based check needs the dataflow jar on the processor path or javac crashes. */
  private static void errorProneDataflowCheck(Path dir) throws IOException {
    Path nulls =
        write(
            dir,
            "ep_dataflow/p/Nulls.java",
            "package p;\n"
                + "final class Nulls {\n"
                + "  int f(boolean b) {\n"
                + "    return (b ? null : \"s\").length();\n"
                + "  }\n"
                + "  String g(boolean b) {\n"
                + "    String s = b ? null : \"s\";\n"
                + "    return s;\n"
                + "  }\n"
                + "}\n");
    String log =
        errorProneCheck(nulls, "STANDARD", false, List.of("-Xep:ReturnMissingNullable:WARN"));
    expect(!log.contains("error.prone.crash"), "dataflow checks do not crash javac", log);
    expect(log.contains("\"exit\":1"), "the dataflow finding fails the build", log);
    expect(log.contains("DereferenceWithNullBranch"), "the dataflow check reports", log);
  }

  /** An old Guava on a consumer's processor path must not shadow the one Error Prone brings. */
  private static void errorProneBeforeConsumerProcessors(Path dir) throws IOException {
    Path stub =
        write(
            dir,
            "old_guava/com/google/common/collect/ImmutableList.java",
            "package com.google.common.collect;\npublic final class ImmutableList {}\n");
    Path classes = Files.createDirectories(dir.resolve("old_guava_classes"));
    int status =
        ToolProvider.getSystemJavaCompiler()
            .run(null, null, null, "-d", classes.toString(), stub.toString());
    expect(status == 0, "the stub Guava compiles", String.valueOf(status));
    Path jar = dir.resolve("old_guava.jar");
    try (JarOutputStream out = new JarOutputStream(Files.newOutputStream(jar))) {
      out.putNextEntry(new JarEntry("com/google/common/collect/ImmutableList.class"));
      out.write(
          Files.readAllBytes(classes.resolve("com/google/common/collect/ImmutableList.class")));
      out.closeEntry();
    }
    Path clean =
        write(
            dir,
            "ep_old/p/Clean.java",
            "package p;\nfinal class Clean {\n  int f() {\n    return 1;\n  }\n}\n");
    String log =
        JavacCheck.check(
            List.of(
                "source=" + clean,
                "processorpath=" + runfile("ERROR_PRONE_JAR"),
                "processorpath=" + runfile("ERROR_PRONE_DATAFLOW_JAR"),
                "processorpath=" + jar,
                "errorprone=" + runfile("ERROR_PRONE_STRICT")));
    expect(log.contains("\"exit\":0"), "Error Prone runs ahead of an old Guava", log);
    expect(log.contains("\"diagnostics\":[]"), "no crash diagnostics", log);
  }

  /** Strict names every off-by-default check of the pinned Error Prone: enabled or excluded. */
  private static void errorProneStrictAccountsForEveryCheck() throws Exception {
    Set<String> disabled = new TreeSet<>();
    try (URLClassLoader loader =
        new URLClassLoader(
            new URL[] {Path.of(runfile("ERROR_PRONE_JAR")).toUri().toURL()},
            ClassLoader.getPlatformClassLoader())) {
      Class<?> suppliers =
          loader.loadClass("com.google.errorprone.scanner.BuiltInCheckerSuppliers");
      for (Object info : (Iterable<?>) suppliers.getField("DISABLED_CHECKS").get(null)) {
        disabled.add((String) info.getClass().getMethod("canonicalName").invoke(info));
      }
    }
    Set<String> enabled = new TreeSet<>();
    for (String line : Files.readAllLines(Path.of(runfile("ERROR_PRONE_STRICT")))) {
      Matcher flag = Pattern.compile("-Xep:(\\w+):WARN").matcher(line);
      if (flag.matches()) {
        enabled.add(flag.group(1));
      }
    }
    Set<String> excluded = new TreeSet<>();
    for (String line : Files.readAllLines(Path.of(runfile("ERROR_PRONE_EXCLUDED")))) {
      int colon = line.indexOf(": ");
      expect(colon > 0 && line.length() > colon + 2, "an exclusion has a reason", line);
      excluded.add(line.substring(0, colon));
    }
    Set<String> overlap = new TreeSet<>(enabled);
    overlap.retainAll(excluded);
    expect(overlap.isEmpty(), "no check is both enabled and excluded", overlap.toString());
    Set<String> missing = new TreeSet<>(disabled);
    missing.removeAll(enabled);
    missing.removeAll(excluded);
    expect(
        missing.isEmpty(), "every off-by-default check is enabled or excluded", missing.toString());
    Set<String> unknown = new TreeSet<>(enabled);
    unknown.addAll(excluded);
    unknown.removeAll(disabled);
    expect(unknown.isEmpty(), "strict names only off-by-default checks", unknown.toString());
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
