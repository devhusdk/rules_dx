package dx.quality.kotlinc;

import dx.quality.worker.Worker;
import java.util.List;

/**
 * Entry point: {@code KotlincMain @params}, or a Bazel persistent worker with {@code
 * --persistent_worker}.
 */
public final class KotlincMain {
  private KotlincMain() {}

  /** Runs the program. */
  public static void main(final String[] args) {
    System.exit(Worker.run("kotlinc_check", List.of(args), KotlincCheck::check));
  }
}
