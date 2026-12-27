package dx.junit;

import java.io.IOException;
import java.io.OutputStream;
import java.io.PrintWriter;
import java.io.StringWriter;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.Locale;
import java.util.Optional;
import java.util.Queue;
import java.util.concurrent.ConcurrentLinkedQueue;
import java.util.regex.Pattern;
import javax.xml.stream.XMLOutputFactory;
import javax.xml.stream.XMLStreamException;
import javax.xml.stream.XMLStreamWriter;

/** Collects the test cases of a run and writes the report that Bazel asks for. */
public final class TestReport {
  /** What XML 1.0 cannot hold. */
  private static final Pattern NOT_XML =
      Pattern.compile("[^\\t\\n\\r\\x{20}-\\x{D7FF}\\x{E000}-\\x{FFFD}\\x{10000}-\\x{10FFFF}]");

  /** The cases in the order in which they ended. */
  private final Queue<TestCase> cases;

  /** Creates a report without cases. */
  public TestReport() {
    cases = new ConcurrentLinkedQueue<>();
  }

  /** How a test case ended. */
  public enum Status {
    /** The test passed. */
    PASSED,
    /** The test did not run to its end, on purpose. */
    SKIPPED,
    /** An assertion failed. */
    FAILURE,
    /** The test broke. */
    ERROR;

    /** Returns the status of a test that threw. */
    public static Status of(Throwable thrown) {
      return thrown instanceof AssertionError ? FAILURE : ERROR;
    }
  }

  /** What a report says about one test. */
  public record TestCase(
      String className,
      String name,
      Duration time,
      Status status,
      String message,
      Optional<Throwable> thrown) {}

  /** Returns what a failure says, or its class if it says nothing. */
  public static String message(Throwable thrown) {
    return Optional.ofNullable(thrown.getMessage()).orElseGet(thrown.getClass()::getName);
  }

  /** Adds a test case. */
  public void add(TestCase testCase) {
    cases.add(testCase);
  }

  /** Writes the report to the file that XML_OUTPUT_FILE names, if it is set. */
  public void write() throws IOException {
    String file = System.getenv("XML_OUTPUT_FILE");
    if (file == null) {
      return;
    }
    try (OutputStream out = Files.newOutputStream(Path.of(file))) {
      XMLStreamWriter xml =
          XMLOutputFactory.newDefaultFactory()
              .createXMLStreamWriter(out, StandardCharsets.UTF_8.name());
      xml.writeStartDocument(StandardCharsets.UTF_8.name(), "1.0");
      xml.writeStartElement("testsuites");
      xml.writeStartElement("testsuite");
      attribute(xml, "name", Optional.ofNullable(System.getenv("TEST_TARGET")).orElse("tests"));
      attribute(xml, "tests", Integer.toString(cases.size()));
      attribute(xml, "failures", count(Status.FAILURE));
      attribute(xml, "errors", count(Status.ERROR));
      attribute(xml, "skipped", count(Status.SKIPPED));
      for (TestCase testCase : cases) {
        writeCase(xml, testCase);
      }
      xml.writeEndDocument();
      xml.close();
    } catch (XMLStreamException e) {
      throw new IOException("cannot write " + file, e);
    }
  }

  private String count(Status status) {
    return Long.toString(cases.stream().filter(entry -> entry.status() == status).count());
  }

  private static void writeCase(XMLStreamWriter xml, TestCase testCase) throws XMLStreamException {
    xml.writeStartElement("testcase");
    attribute(xml, "classname", testCase.className());
    attribute(xml, "name", testCase.name());
    attribute(xml, "time", String.format(Locale.ROOT, "%.3f", testCase.time().toNanos() / 1e9));
    if (testCase.status() != Status.PASSED) {
      xml.writeStartElement(testCase.status().name().toLowerCase(Locale.ROOT));
      attribute(xml, "message", testCase.message());
      if (testCase.thrown().isPresent()) {
        Throwable thrown = testCase.thrown().get();
        attribute(xml, "type", thrown.getClass().getName());
        StringWriter trace = new StringWriter();
        thrown.printStackTrace(new PrintWriter(trace));
        xml.writeCharacters(clean(trace.toString()));
      }
      xml.writeEndElement();
    }
    xml.writeEndElement();
  }

  private static void attribute(XMLStreamWriter xml, String name, String value)
      throws XMLStreamException {
    xml.writeAttribute(name, clean(value));
  }

  private static String clean(String text) {
    return NOT_XML.matcher(text).replaceAll("\uFFFD");
  }
}
