package dx.quality.javac;

import dx.quality.worker.Worker;
import java.util.List;

/**
 * Entry point: {@code JavacMain @params}, or a Bazel persistent worker with {@code
 * --persistent_worker}.
 *
 * <p>Exits 0 whenever javac ran, whatever javac returned, because the log carries javac's own exit
 * status. A non-zero exit means the driver itself failed.
 */
public final class JavacMain {
  private JavacMain() {}

  /** Runs the program. */
  public static void main(final String[] args) {
    System.exit(Worker.run("javac_check", List.of(args), JavacCheck::check));
  }
}
