package dx.quality.scalac;

import dx.quality.worker.Worker;
import java.util.List;

/**
 * Entry point: {@code ScalacMain @params}, or a Bazel persistent worker with {@code
 * --persistent_worker}.
 */
public final class ScalacMain {
  private ScalacMain() {}

  /** Runs the program. */
  public static void main(final String[] args) {
    System.exit(Worker.run("scalac_check", List.of(args), ScalacCheck::check));
  }
}
