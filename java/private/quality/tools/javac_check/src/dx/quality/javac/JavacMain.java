package dx.quality.javac;

import dx.quality.worker.Worker;
import java.util.List;

/** Runs the javac check once or as a Bazel persistent worker. */
public final class JavacMain {
  private JavacMain() {}

  /** Runs the program. */
  public static void main(final String[] args) {
    System.exit(Worker.run("javac_check", List.of(args), JavacCheck::check));
  }
}
