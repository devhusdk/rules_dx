package dx.quality.kotlinc;

import dx.quality.worker.Worker;
import java.util.List;

/**
 * Entry point: {@code Main @params}, or a Bazel persistent worker with {@code --persistent_worker}.
 *
 * <p>Exits 0 whenever kotlinc ran, whatever kotlinc returned, because the log carries kotlinc's own
 * exit status. A non-zero exit means the driver itself failed.
 */
public final class Main {
  private Main() {}

  /** Runs the program. */
  public static void main(final String[] args) {
    System.exit(Worker.run("kotlinc_check", List.of(args), KotlincCheck::check));
  }
}
