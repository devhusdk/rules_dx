package dx.quality.scalac;

import dx.quality.worker.Worker;
import java.io.IOException;
import java.util.List;

/** Runs the scalac check once and keeps the message of the exception it ends in as its log. */
public final class ScalacFailure {
  private ScalacFailure() {}

  /** Runs the program. */
  public static void main(final String[] args) {
    System.exit(Worker.run("scalac_failure", List.of(args), ScalacFailure::check));
  }

  private static String check(final List<String> request) {
    try {
      return "no failure: " + ScalacCheck.check(request);
    } catch (IOException err) {
      return "failed: " + err.getMessage();
    }
  }
}
