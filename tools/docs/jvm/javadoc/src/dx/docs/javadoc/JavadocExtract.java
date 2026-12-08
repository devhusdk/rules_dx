package dx.docs.javadoc;

import java.io.IOException;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import javax.tools.DocumentationTool;
import javax.tools.ToolProvider;

/** Runs the Javadoc tool in-process with {@link IrDoclet} and writes one API record file. */
public final class JavadocExtract {
  /** The option that names the srcs manifest. */
  private static final String SRCS_MANIFEST = "--srcs-manifest";

  /** The option that names the classpath file. */
  private static final String CLASSPATH_FILE = "--classpath-file";

  /** The option that names the file listing the jars this target owns. */
  private static final String OWN_JARS_FILE = "--own-jars-file";

  /** The option that names the release the sources compile for. */
  private static final String RELEASE = "--release";

  /** The option that names the record to write. */
  private static final String OUT = "--out";

  /** Every option, all of which are required. */
  private static final List<String> REQUIRED_OPTIONS =
      List.of(SRCS_MANIFEST, CLASSPATH_FILE, OWN_JARS_FILE, RELEASE, OUT);

  private JavadocExtract() {}

  /** Entry point; exits 1 and writes no output when the sources do not compile. */
  public static void main(final String... args) {
    try {
      System.exit(run(args));
    } catch (IOException error) {
      ExtractLog.ERR.println("javadoc_extract: " + error.getMessage());
      System.exit(1);
    }
  }

  private static int run(final String... args) throws IOException {
    final Map<String, String> options = new ConcurrentHashMap<>();
    final String problem = parse(args, options);
    if (problem != null) {
      return usage(problem);
    }
    final DocumentationTool tool = ToolProvider.getSystemDocumentationTool();
    if (tool == null) {
      ExtractLog.ERR.println(
          "javadoc_extract: the Java runtime has no jdk.javadoc module; use a full JDK");
      return 1;
    }
    final Optional<List<Path>> sources = ExtractInputs.readSources(options.get(SRCS_MANIFEST));
    if (sources.isEmpty()) {
      return 1;
    }
    final Optional<Set<String>> classpath =
        ExtractInputs.readClasspath(options.get(CLASSPATH_FILE), options.get(OWN_JARS_FILE));
    if (classpath.isEmpty()) {
      return 1;
    }
    return new DocumentationRun(
            tool,
            options.get(RELEASE),
            options.get(SRCS_MANIFEST),
            options.get(OUT),
            sources.get(),
            classpath.get())
        .execute();
  }

  /** Fills {@code options} from the arguments; returns what is wrong with them, or null. */
  private static String parse(final String[] args, final Map<String, String> options) {
    for (int index = 0; index < args.length; index += 2) {
      if (index + 1 >= args.length) {
        return args[index] + " needs a value";
      }
      if (!REQUIRED_OPTIONS.contains(args[index])) {
        return "unknown argument '" + args[index] + "'";
      }
      options.put(args[index], args[index + 1]);
    }
    return options.keySet().containsAll(REQUIRED_OPTIONS)
        ? null
        : "--srcs-manifest, --classpath-file, --own-jars-file, --release and --out are required";
  }

  private static int usage(final String message) {
    ExtractLog.ERR.println(
        "javadoc_extract: "
            + message
            + "\nusage: javadoc_extract --srcs-manifest FILE --classpath-file FILE"
            + " --own-jars-file FILE --release N --out FILE");
    return 2;
  }
}
