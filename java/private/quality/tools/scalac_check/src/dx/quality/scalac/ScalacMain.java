package dx.quality.scalac;

import dx.quality.worker.Worker;
import java.util.List;

/**
 * Entry point: {@code ScalacMain @params}, or a Bazel persistent worker with {@code
 * --persistent_worker}.
 *
 * <p>Exits 0 whenever scalac ran, whatever scalac returned, because the log carries scalac's own
 * exit status. A non-zero exit means the driver itself failed.
 */
public final class ScalacMain {
  private ScalacMain() {}

  /** Runs the program. */
  public static void main(final String[] args) {
    System.exit(Worker.run("scalac_check", List.of(args), ScalacCheck::check));
  }
}
