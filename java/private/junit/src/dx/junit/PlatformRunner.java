package dx.junit;

import java.io.FileDescriptor;
import java.io.FileOutputStream;
import java.io.PrintWriter;
import java.nio.charset.Charset;
import java.util.regex.Pattern;
import org.junit.platform.engine.FilterResult;
import org.junit.platform.engine.discovery.DiscoverySelectors;
import org.junit.platform.engine.support.descriptor.MethodSource;
import org.junit.platform.launcher.PostDiscoveryFilter;
import org.junit.platform.launcher.core.LauncherDiscoveryRequestBuilder;
import org.junit.platform.launcher.core.LauncherFactory;
import org.junit.platform.launcher.listeners.SummaryGeneratingListener;
import org.junit.platform.launcher.listeners.TestExecutionSummary;

/** Runs the test classes of a Bazel test on the JUnit Platform. */
public final class PlatformRunner {
  /** How many stack frames a failure prints. */
  private static final int MAX_FRAMES = 100;

  /** Separates the class names. */
  private static final Pattern COMMA = Pattern.compile(",");

  private PlatformRunner() {}

  /** Runs the classes that the system property bazel.test_suite names. */
  public static void main(String[] args) {
    LauncherDiscoveryRequestBuilder request = LauncherDiscoveryRequestBuilder.request();
    for (String name : COMMA.split(System.getProperty("bazel.test_suite"), -1)) {
      request.selectors(DiscoverySelectors.selectClass(name));
    }
    String only = System.getenv("TESTBRIDGE_TEST_ONLY");
    if (only != null && !only.isEmpty()) {
      request.filters(matching(Pattern.compile(only)));
    }
    SummaryGeneratingListener listener = new SummaryGeneratingListener();
    LauncherFactory.create().execute(request.build(), listener);
    TestExecutionSummary summary = listener.getSummary();
    try (PrintWriter out =
        new PrintWriter(
            new FileOutputStream(FileDescriptor.out),
            /* autoFlush= */ false,
            Charset.defaultCharset())) {
      summary.printFailuresTo(out, MAX_FRAMES);
      summary.printTo(out);
    }
    System.exit(summary.getTotalFailureCount() == 0 ? 0 : 1);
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
