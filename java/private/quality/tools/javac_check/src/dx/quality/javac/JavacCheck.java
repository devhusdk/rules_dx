package dx.quality.javac;

import dx.quality.worker.Diagnostics;
import dx.quality.worker.Diagnostics.Entry;
import java.io.File;
import java.io.IOException;
import java.io.StringWriter;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import javax.tools.Diagnostic;
import javax.tools.DiagnosticCollector;
import javax.tools.JavaCompiler;
import javax.tools.JavaFileObject;
import javax.tools.StandardJavaFileManager;
import javax.tools.StandardLocation;
import javax.tools.ToolProvider;

/** Runs javac up to flow analysis on a target's sources and renders a JSON log. */
public final class JavacCheck {

  private JavacCheck() {}

  private static final Set<String> JAVABUILDER_IGNORED_WARNINGS =
      Set.of(
          "compiler.warn.proc.unmatched.processor.options",
          "compiler.warn.big.major.version",
          "compiler.warn.proc.processor.incompatible.source.version",
          "compiler.warn.unknown.enum.constant",
          "compiler.warn.unknown.enum.constant.reason",
          "compiler.warn.annotation.method.not.found",
          "compiler.warn.annotation.method.not.found.reason");

  private static final String WERROR_CODE = "compiler.err.warnings.and.werror";

  /**
   * Checks the request and returns the JSON log.
   *
   * <p>Each request line is {@code key=value}. Keys are {@code source}, {@code srcjar}, {@code
   * classpath}, {@code bootclasspath}, {@code processorpath}, {@code processor}, {@code javacopt}
   * and {@code errorprone}; they may repeat. Without a {@code processor} the check runs with {@code
   * -proc:none}. Each {@code errorprone} value is a file with one Error Prone flag per line; the
   * plugin itself must be on the {@code processorpath}.
   */
  public static String check(List<String> request) throws IOException {
    List<String> sources = new ArrayList<>();
    List<String> srcjars = new ArrayList<>();
    List<String> classpath = new ArrayList<>();
    List<String> bootclasspath = new ArrayList<>();
    List<String> processorpath = new ArrayList<>();
    List<String> processors = new ArrayList<>();
    List<String> options = new ArrayList<>();
    List<String> errorProne = new ArrayList<>();
    boolean errorProneRequested = false;
    for (String line : request) {
      if (line.isEmpty()) {
        continue;
      }
      int split = line.indexOf('=');
      if (split < 0) {
        throw new IOException("malformed request line: " + line);
      }
      String value = line.substring(split + 1);
      switch (line.substring(0, split)) {
        case "source":
          sources.add(value);
          break;
        case "srcjar":
          srcjars.add(value);
          break;
        case "classpath":
          classpath.add(value);
          break;
        case "bootclasspath":
          bootclasspath.add(value);
          break;
        case "processorpath":
          processorpath.add(value);
          break;
        case "processor":
          processors.add(value);
          break;
        case "javacopt":
          options.add(value);
          break;
        case "errorprone":
          errorProneRequested = true;
          errorProne.addAll(flagLines(Path.of(value)));
          break;
        default:
          throw new IOException("unknown request key: " + line.substring(0, split));
      }
    }
    JavaCompiler compiler = ToolProvider.getSystemJavaCompiler();
    if (compiler == null) {
      throw new IOException("the running JVM has no system java compiler");
    }
    Path work = Files.createTempDirectory("javac_check");
    try {
      Path classes = Files.createDirectory(work.resolve("classes"));
      List<String> inputs = new ArrayList<>(sources);
      Map<String, String> names = new LinkedHashMap<>();
      int index = 0;
      for (String srcjar : srcjars) {
        inputs.addAll(
            Diagnostics.extract(
                srcjar, Files.createDirectory(work.resolve("srcjar" + index)), names, ".java"));
        index++;
      }
      boolean werror = options.removeIf("-Werror"::equals);
      // -Xep flags are plugin arguments, not javac options; they follow the tier flags so a
      // consumer's own -Xep:Check:OFF wins.
      List<String> consumerFlags = options.stream().filter(o -> o.startsWith("-Xep")).toList();
      options.removeAll(consumerFlags);
      List<String> args = new ArrayList<>(options);
      args.addAll(
          List.of(
              "-XDshould-stop.ifError=FLOW",
              "-XDshould-stop.ifNoError=FLOW",
              "-d",
              classes.toString()));
      if (!classpath.isEmpty()) {
        args.addAll(List.of("-classpath", String.join(File.pathSeparator, classpath)));
      }
      if (!bootclasspath.isEmpty()) {
        // A platform class path stands in for --system, which javac warns about under -source.
        args.add("-Xlint:-options");
      }
      if (processors.isEmpty()) {
        args.add("-proc:none");
      } else {
        args.addAll(List.of("-processor", String.join(",", processors)));
      }
      if (!processorpath.isEmpty()) {
        args.addAll(List.of("-processorpath", String.join(File.pathSeparator, processorpath)));
      }
      if (errorProneRequested) {
        args.add("-XDcompilePolicy=simple");
        List<String> flags = new ArrayList<>(errorProne);
        flags.addAll(consumerFlags);
        args.add(("-Xplugin:ErrorProne " + String.join(" ", flags)).strip());
      }
      DiagnosticCollector<JavaFileObject> collector = new DiagnosticCollector<>();
      int exit;
      try (StandardJavaFileManager files =
          compiler.getStandardFileManager(collector, Locale.ROOT, StandardCharsets.UTF_8)) {
        if (!bootclasspath.isEmpty()) {
          // The -bootclasspath flag is rejected with -source/-target 9+; JavaBuilder sets the
          // location on the file manager instead.
          List<Path> boot = new ArrayList<>();
          for (String entry : bootclasspath) {
            boot.add(Path.of(entry));
          }
          files.setLocationFromPaths(StandardLocation.PLATFORM_CLASS_PATH, boot);
        }
        List<File> units = new ArrayList<>();
        for (String input : inputs) {
          units.add(new File(input));
        }
        boolean ok =
            compiler
                .getTask(
                    new StringWriter(),
                    files,
                    collector,
                    args,
                    null,
                    files.getJavaFileObjectsFromFiles(units))
                .call();
        exit = ok ? 0 : 1;
      }
      List<Entry> entries = new ArrayList<>();
      for (Diagnostic<? extends JavaFileObject> d : collector.getDiagnostics()) {
        if (!JAVABUILDER_IGNORED_WARNINGS.contains(d.getCode())) {
          entries.add(entry(d, names));
        }
      }
      if (werror && entries.stream().anyMatch(e -> "warning".equals(e.severity()))) {
        entries.add(
            new Entry("", 0, 0, "error", WERROR_CODE, "warnings found and -Werror specified"));
        exit = 1;
      }
      Diagnostics.sort(entries);
      return Diagnostics.render("javac", exit, entries);
    } finally {
      Diagnostics.delete(work);
    }
  }

  private static List<String> flagLines(Path file) throws IOException {
    return Files.readAllLines(file, StandardCharsets.UTF_8).stream()
        .map(String::strip)
        .filter(flag -> !flag.isEmpty())
        .toList();
  }

  private static Entry entry(Diagnostic<? extends JavaFileObject> d, Map<String, String> names) {
    String severity;
    switch (d.getKind()) {
      case ERROR:
        severity = "error";
        break;
      case WARNING:
      case MANDATORY_WARNING:
        severity = "warning";
        break;
      default:
        severity = "note";
        break;
    }
    JavaFileObject source = d.getSource();
    boolean located = source != null && d.getLineNumber() > 0 && d.getColumnNumber() > 0;
    return new Entry(
        source == null ? "" : names.getOrDefault(source.getName(), source.getName()),
        located ? d.getLineNumber() : 0,
        located ? d.getColumnNumber() : 0,
        severity,
        String.valueOf(d.getCode()),
        Diagnostics.stable(d.getMessage(Locale.ROOT), names));
  }
}
