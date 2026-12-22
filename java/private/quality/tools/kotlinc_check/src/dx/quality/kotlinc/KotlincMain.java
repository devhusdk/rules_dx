package dx.quality.kotlinc;

import dx.quality.worker.Worker;
import java.util.List;

/** Runs the kotlinc check once or as a Bazel persistent worker. */
public final class KotlincMain {
  private KotlincMain() {}

  /** Runs the program. */
  public static void main(final String[] args) {
    System.exit(Worker.run("kotlinc_check", List.of(args), KotlincCheck::check));
  }
}
