package dx.docs.javadoc;

import java.io.File;
import java.io.IOException;
import java.io.PrintWriter;
import java.io.StringWriter;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.List;
import java.util.Set;
import javax.tools.Diagnostic;
import javax.tools.DiagnosticCollector;
import javax.tools.DocumentationTool;
import javax.tools.JavaFileObject;
import javax.tools.StandardJavaFileManager;

/** One in-process run of the Javadoc tool with {@link IrDoclet}. */
final class DocumentationRun {
  /** The Javadoc tool. */
  private final DocumentationTool tool;

  /** The {@code --release} the sources are compiled for. */
  private final String release;

  /** The srcs manifest handed to the doclet. */
  private final String manifest;

  /** The record the doclet writes. */
  private final String out;

  /** The sources to document. */
  private final List<Path> sources;

  /** The classpath jars. */
  private final Set<String> classpath;

  /** Creates a run over {@code sources} that writes {@code out}. */
  /* default */ DocumentationRun(
      final DocumentationTool tool,
      final String release,
      final String manifest,
      final String out,
      final List<Path> sources,
      final Set<String> classpath) {
    this.tool = tool;
    this.release = release;
    this.manifest = manifest;
    this.out = out;
    this.sources = sources;
    this.classpath = classpath;
  }

  /** Runs the tool; returns the exit code, deleting the record when the run failed. */
  /* default */ int execute() throws IOException {
    final Path output = Paths.get(out);
    Files.deleteIfExists(output);
    final DiagnosticCollector<JavaFileObject> diagnostics = new DiagnosticCollector<>();
    final boolean succeeded = call(diagnostics);
    final boolean errors = print(diagnostics);
    if (!succeeded || errors || !Files.isRegularFile(output)) {
      Files.deleteIfExists(output);
      ExtractLog.ERR.println("javadoc_extract: the sources could not be documented");
      return 1;
    }
    return 0;
  }

  private boolean call(final DiagnosticCollector<JavaFileObject> diagnostics) throws IOException {
    try (StandardJavaFileManager files =
        tool.getStandardFileManager(diagnostics, null, StandardCharsets.UTF_8)) {
      final StringWriter log = new StringWriter();
      final boolean succeeded =
          tool.getTask(
                  new PrintWriter(log),
                  files,
                  diagnostics,
                  IrDoclet.class,
                  toolOptions(),
                  files.getJavaFileObjectsFromPaths(sources))
              .call();
      if (!log.toString().isEmpty()) {
        ExtractLog.ERR.print(log);
      }
      return succeeded;
    }
  }

  private List<String> toolOptions() {
    return List.of(
        "-public",
        "--release",
        release,
        "-classpath",
        String.join(File.pathSeparator, classpath),
        "-encoding",
        "UTF-8",
        "-quiet",
        "--dx-out",
        out,
        "--dx-manifest",
        manifest);
  }

  private static boolean print(final DiagnosticCollector<JavaFileObject> diagnostics) {
    boolean errors = false;
    for (final Diagnostic<? extends JavaFileObject> diagnostic : diagnostics.getDiagnostics()) {
      ExtractLog.ERR.println(diagnostic);
      errors |= isError(diagnostic);
    }
    return errors;
  }

  private static boolean isError(final Diagnostic<?> diagnostic) {
    return kindOf(diagnostic) == Diagnostic.Kind.ERROR;
  }

  private static Diagnostic.Kind kindOf(final Diagnostic<?> diagnostic) {
    return diagnostic.getKind();
  }
}
