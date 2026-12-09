package dx.quality.scalac;

import static dx.quality.checktest.CheckTestSupport.SOURCE;
import static dx.quality.checktest.CheckTestSupport.expect;
import static dx.quality.checktest.CheckTestSupport.write;

import dx.quality.worker.Diagnostics.Entry;
import java.io.IOException;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;

/** Werror settling and direct dependency cases of {@link ScalacCheckTest}. */
final class ScalacSettleCases {
  /** The warning severity. */
  private static final String WARNING = "warning";

  private ScalacSettleCases() {}

  private static Entry entry(final String severity, final String code) {
    return new Entry("", 0, 0, severity, code, "m");
  }

  static void settleDropsDepOnlyWerror() {
    final List<Entry> entries = new ArrayList<>();
    entries.add(entry(WARNING, ScalacCheck.UNUSED_DEP_CODE));
    entries.add(entry("error", ScalacCheck.WERROR_CODE));
    expect(ScalacCheck.settle(entries) == 0, "dep-only warnings exit 0", "");
    expect(entries.size() == 1, "werror entry is dropped", "");
  }

  static void missingDepWarningHasItsOwnCode() {
    final String message =
        "Target '//p:dep' is used but isn't explicitly declared, please add it to the deps.";
    expect(
        ScalacCheck.codeOf(WARNING, "", message).equals(ScalacCheck.MISSING_DEP_CODE),
        "missing dep code",
        "");
    expect(
        ScalacCheck.codeOf(WARNING, "A.scala", message).equals(ScalacCheck.MISSING_DEP_CODE),
        "positioned missing dep code",
        "");
    final List<Entry> entries = new ArrayList<>();
    entries.add(entry(WARNING, ScalacCheck.MISSING_DEP_CODE));
    entries.add(entry("error", ScalacCheck.WERROR_CODE));
    expect(ScalacCheck.settle(entries) == 0, "missing dep only warnings exit 0", "");
  }

  static void settleKeepsMixedWerror() {
    final List<Entry> entries = new ArrayList<>();
    entries.add(entry(WARNING, ScalacCheck.UNUSED_DEP_CODE));
    entries.add(entry(WARNING, ScalacCheck.GENERIC_CODE));
    entries.add(entry("error", ScalacCheck.WERROR_CODE));
    expect(ScalacCheck.settle(entries) == 1, "mixed warnings still fail", "");
    expect(entries.size() == 3, "werror entry is kept", "");
  }

  static void analyzerKeyIsAccepted(final Path dir) throws IOException {
    final Path source = write(dir, "analyzer/A.scala", "object A { def f: Int = 1 }\n");
    try {
      ScalacCheckTest.check(List.of(SOURCE + source, "analyzer=" + dir.resolve("missing.jar")));
    } catch (IOException err) {
      expect(
          !String.valueOf(err.getMessage()).contains("unknown request key"),
          "analyzer= is a known key",
          err.getMessage());
    }
  }

  static void directOptionsPairJarsWithTargets() throws IOException {
    final List<String> options =
        ScalacCheck.directOptions(
            List.of("a/x.jar\t//a:x", "a/y.jar\t//a:x", "b/z\\;1.jar\t//b:z\\;1"));
    final String log = String.join("\n", options);
    expect(
        options.equals(
            List.of(
                "-P:dependency-analyzer:direct-jars:a/x.jar;a/y.jar;b/z\\;1.jar",
                "-P:dependency-analyzer:direct-targets://a:x;//a:x;//b:z\\;1")),
        "direct= values become aligned direct-jars and direct-targets options",
        log);
    String malformed = "";
    try {
      ScalacCheck.directOptions(List.of("a/x.jar"));
    } catch (IOException err) {
      malformed = err.getMessage();
    }
    expect(
        malformed.contains("malformed direct="), "a direct= value without a tab fails", malformed);
  }

  static void directWithoutAnalyzerFails(final Path dir) throws IOException {
    final Path source = write(dir, "direct/A.scala", "object A { def f: Int = 1 }\n");
    String missing = "";
    try {
      ScalacCheckTest.check(List.of(SOURCE + source, "direct=a/x.jar\t//a:x"));
    } catch (IOException err) {
      missing = err.getMessage();
    }
    expect(missing.contains("no analyzer="), "direct= without analyzer= fails", missing);
  }
}
