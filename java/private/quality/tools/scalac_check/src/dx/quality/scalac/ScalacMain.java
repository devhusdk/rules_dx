package dx.quality.scalac;

import dx.quality.worker.Worker;
import java.util.List;

/** Runs the scalac check once or as a Bazel persistent worker. */
public final class ScalacMain {
  private ScalacMain() {}

  /** Runs the program. */
  public static void main(final String[] args) {
    System.exit(Worker.run("scalac_check", List.of(args), ScalacCheck::check));
  }
}
