package dx.quality.scalac;

import static dx.quality.checktest.CheckTestSupport.EXIT_FAILED;
import static dx.quality.checktest.CheckTestSupport.expect;
import static dx.quality.checktest.CheckTestSupport.log;

import dx.quality.checktest.CheckTestSupport;
import java.io.IOException;

/** Tests the logs {@link ScalacCheck} wrote in build actions with the Scala 3 compiler. */
public final class Scala3CheckTest {
  private Scala3CheckTest() {}

  /** Runs the program. */
  public static void main(final String[] args) throws IOException {
    ScalaCheckLogs.clean();
    ScalaCheckLogs.strictFlags("nused");
    ScalaCheckLogs.wartremover();
    ScalaCheckLogs.typeError();
    Scala3WarningCases.deprecation();
    Scala3WarningCases.werror();
    Scala3WarningCases.unused();
    Scala3WarningCases.guards();
    badOption();
    ScalaCheckLogs.srcjar();
    ScalaCheckLogs.javaSource();
    ScalaCheckLogs.malformed();
    CheckTestSupport.ok();
  }

  private static void badOption() throws IOException {
    final String log = log("bad_option");
    expect(log.contains(EXIT_FAILED), "a bad option exits 1", log);
    expect(log.contains("\"severity\":\"error\""), "a bad option is an error diagnostic", log);
  }
}
