package dx.docs.javadoc;

import java.io.File;
import java.io.FileDescriptor;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.PrintStream;
import java.io.PrintWriter;
import java.io.StringWriter;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import java.util.TreeSet;
import javax.tools.Diagnostic;
import javax.tools.DiagnosticCollector;
import javax.tools.DocumentationTool;
import javax.tools.JavaFileObject;
import javax.tools.StandardJavaFileManager;
import javax.tools.ToolProvider;

/** Runs the Javadoc tool in-process with {@link IrDoclet} and writes one API record file. */
public final class Main {
  private static final PrintStream STDERR = utf8Stderr();
  private static final String SRCS_MANIFEST = "--srcs-manifest";
  private static final String CLASSPATH_FILE = "--classpath-file";
  private static final String OWN_JARS_FILE = "--own-jars-file";
  private static final String RELEASE = "--release";
  private static final String OUT = "--out";
  private static final List<String> REQUIRED_OPTIONS =
      List.of(SRCS_MANIFEST, CLASSPATH_FILE, OWN_JARS_FILE, RELEASE, OUT);

  private Main() {}

  private static PrintStream utf8Stderr() {
    final boolean autoFlush = true;
    return new PrintStream(
        new FileOutputStream(FileDescriptor.err), autoFlush, StandardCharsets.UTF_8);
  }

  /** Entry point; exits 1 and writes no output when the sources do not compile. */
  public static void main(final String[] args) {
    try {
      System.exit(run(args));
    } catch (IOException error) {
      STDERR.println("javadoc_extract: " + error.getMessage());
      System.exit(1);
    }
  }

  private static int run(final String[] args) throws IOException {
    final Map<String, String> options = new HashMap<>();
    for (int index = 0; index < args.length; index += 2) {
      if (index + 1 >= args.length) {
        return usage(args[index] + " needs a value");
      }
      if (!REQUIRED_OPTIONS.contains(args[index])) {
        return usage("unknown argument '" + args[index] + "'");
      }
      options.put(args[index], args[index + 1]);
    }
    if (!options.keySet().containsAll(REQUIRED_OPTIONS)) {
      return usage(
          "--srcs-manifest, --classpath-file, --own-jars-file, --release and --out are required");
    }
    final DocumentationTool tool = ToolProvider.getSystemDocumentationTool();
    if (tool == null) {
      STDERR.println("javadoc_extract: the Java runtime has no jdk.javadoc module; use a full JDK");
      return 1;
    }
    final String manifest = options.get(SRCS_MANIFEST);
    final Optional<List<Path>> sources = readSources(manifest);
    if (sources.isEmpty()) {
      return 1;
    }
    final Optional<Set<String>> classpath =
        readClasspath(options.get(CLASSPATH_FILE), options.get(OWN_JARS_FILE));
    if (classpath.isEmpty()) {
      return 1;
    }
    return document(
        tool, options.get(RELEASE), manifest, options.get(OUT), sources.get(), classpath.get());
  }

  /** Returns the existing sources of the manifest, or nothing after reporting why. */
  private static Optional<List<Path>> readSources(final String manifest) throws IOException {
    final List<Path> sources = new ArrayList<>();
    for (final String line : Files.readAllLines(Paths.get(manifest), StandardCharsets.UTF_8)) {
      if (line.isEmpty()) {
        continue;
      }
      final Path source = Paths.get(line.split("\t", -1)[0]);
      if (!Files.isRegularFile(source)) {
        STDERR.println("javadoc_extract: missing source " + source);
        return Optional.empty();
      }
      sources.add(source);
    }
    if (sources.isEmpty()) {
      STDERR.println("javadoc_extract: the srcs manifest lists no sources");
      return Optional.empty();
    }
    return Optional.of(sources);
  }

  /** Returns the classpath jars this target does not own, or nothing when one is missing. */
  private static Optional<Set<String>> readClasspath(
      final String classpathFile, final String ownJarsFile) throws IOException {
    final Set<String> ownJars =
        new HashSet<>(Files.readAllLines(Paths.get(ownJarsFile), StandardCharsets.UTF_8));
    // The classpath file lists every jar once in build order; sorting keeps the output stable.
    final Set<String> classpath = new TreeSet<>();
    for (final String line : Files.readAllLines(Paths.get(classpathFile), StandardCharsets.UTF_8)) {
      if (line.isEmpty() || ownJars.contains(line)) {
        continue;
      }
      if (!Files.exists(Paths.get(line))) {
        STDERR.println("javadoc_extract: missing classpath entry " + line);
        return Optional.empty();
      }
      classpath.add(line);
    }
    return Optional.of(classpath);
  }

  private static int document(
      final DocumentationTool tool,
      final String release,
      final String manifest,
      final String out,
      final List<Path> sources,
      final Set<String> classpath)
      throws IOException {
    final Path output = Paths.get(out);
    Files.deleteIfExists(output);
    final DiagnosticCollector<JavaFileObject> diagnostics = new DiagnosticCollector<>();
    final boolean ok;
    try (StandardJavaFileManager files =
        tool.getStandardFileManager(diagnostics, null, StandardCharsets.UTF_8)) {
      final List<String> options = new ArrayList<>();
      options.add("-public");
      options.add("--release");
      options.add(release);
      options.add("-classpath");
      options.add(String.join(File.pathSeparator, classpath));
      options.add("-encoding");
      options.add("UTF-8");
      options.add("-quiet");
      options.add("--dx-out");
      options.add(out);
      options.add("--dx-manifest");
      options.add(manifest);
      final StringWriter log = new StringWriter();
      final DocumentationTool.DocumentationTask task =
          tool.getTask(
              new PrintWriter(log),
              files,
              diagnostics,
              IrDoclet.class,
              options,
              files.getJavaFileObjectsFromPaths(sources));
      ok = task.call();
      if (!log.toString().isEmpty()) {
        STDERR.print(log);
      }
    }
    boolean errors = false;
    for (final Diagnostic<? extends JavaFileObject> diagnostic : diagnostics.getDiagnostics()) {
      STDERR.println(diagnostic);
      errors |= diagnostic.getKind() == Diagnostic.Kind.ERROR;
    }
    if (!ok || errors || !Files.isRegularFile(output)) {
      Files.deleteIfExists(output);
      STDERR.println("javadoc_extract: the sources could not be documented");
      return 1;
    }
    return 0;
  }

  private static int usage(final String message) {
    STDERR.println(
        "javadoc_extract: "
            + message
            + "\nusage: javadoc_extract --srcs-manifest FILE --classpath-file FILE"
            + " --own-jars-file FILE --release N --out FILE");
    return 2;
  }
}
