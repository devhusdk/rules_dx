package dx.junit;

import java.io.IOException;
import java.io.PrintStream;
import java.io.PrintWriter;
import java.nio.charset.Charset;
import java.util.function.UnaryOperator;
import java.util.regex.Pattern;
import org.junit.platform.engine.FilterResult;
import org.junit.platform.engine.discovery.DiscoverySelectors;
import org.junit.platform.engine.support.descriptor.MethodSource;
import org.junit.platform.launcher.PostDiscoveryFilter;
import org.junit.platform.launcher.core.LauncherDiscoveryRequestBuilder;
import org.junit.platform.launcher.core.LauncherFactory;
import org.junit.platform.launcher.listeners.SummaryGeneratingListener;

/** Runs the test classes of a Bazel test on the JUnit Platform. */
public final class PlatformRunner {
  /** How many stack frames a failure prints. */
  private static final int MAX_FRAMES = 100;

  /** Separates the class names. */
  private static final Pattern COMMA = Pattern.compile(",");

  private PlatformRunner() {}

  /** Runs the classes that the system property bazel.test_suite names. */
  public static void main(String[] args) throws IOException, ReflectiveOperationException {
    TestClasses.select(UnaryOperator.identity());
    boolean passed;
    PrematureExit.arm();
    try {
      passed = run();
    } finally {
      PrematureExit.disarm();
    }
    System.exit(passed ? 0 : 1);
  }

  private static boolean run() throws IOException {
    LauncherDiscoveryRequestBuilder request = LauncherDiscoveryRequestBuilder.request();
    for (String name : COMMA.split(System.getProperty("bazel.test_suite"), -1)) {
      request.selectors(DiscoverySelectors.selectClass(name));
    }
    String only = System.getenv("TESTBRIDGE_TEST_ONLY");
    if (only != null && !only.isEmpty()) {
      request.filters(matching(Pattern.compile(only)));
    }
    TestReport report = new TestReport();
    SummaryGeneratingListener listener = new SummaryGeneratingListener();
    try (PrintStream out = OpenStream.keepStandardStreams();
        PrintWriter writer =
            new PrintWriter(out, /* autoFlush= */ false, Charset.defaultCharset())) {
      LauncherFactory.create().execute(request.build(), listener, new ReportListener(report::add));
      listener.getSummary().printFailuresTo(writer, MAX_FRAMES);
      listener.getSummary().printTo(writer);
    }
    report.write();
    return listener.getSummary().getTotalFailureCount() == 0;
  }

  /** Keeps the test methods whose class#method matches, as Bazel's JUnit 4 runner does. */
  private static PostDiscoveryFilter matching(Pattern pattern) {
    return descriptor ->
        FilterResult.includedIf(
            descriptor
                .getSource()
                .filter(MethodSource.class::isInstance)
                .map(MethodSource.class::cast)
                .map(source -> source.getClassName() + "#" + source.getMethodName())
                .map(name -> pattern.matcher(name).find())
                .orElseGet(() -> !descriptor.isTest()));
  }
}
