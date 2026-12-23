package dx.quality.scalac;

import dx.quality.checktest.CheckTestSupport;
import java.io.IOException;

/** Tests the logs {@link ScalacCheck} wrote in build actions, and the steps around the compiler. */
public final class ScalacCheckTest {
  private ScalacCheckTest() {}

  /** Runs the program. */
  public static void main(final String[] args) throws IOException {
    ScalaCheckLogs.clean();
    ScalaCheckLogs.strictFlags("toString");
    ScalaCheckLogs.wartremover();
    ScalaCheckLogs.typeError();
    ScalacWarningCases.deprecation();
    ScalacWarningCases.werror();
    ScalacWarningCases.unused();
    ScalacWarningCases.unusedOverridesInfo();
    ScalacWarningCases.guards();
    ScalaCheckLogs.srcjar();
    ScalaCheckLogs.javaSource();
    ScalaCheckLogs.malformed();
    ScalacSettleCases.settleDropsDepOnlyWerror();
    ScalacSettleCases.settleKeepsMixedWerror();
    ScalacSettleCases.missingDepWarningHasItsOwnCode();
    ScalacSettleCases.analyzerKeyIsAccepted();
    ScalacSettleCases.directOptionsPairJarsWithTargets();
    ScalacSettleCases.directWithoutAnalyzerFails();
    CheckTestSupport.ok();
  }
}
