package dx.quality.javac;

import dx.quality.worker.Worker;
import java.util.List;

public final class Main {
  private Main() {}

  public static void main(final String[] args) {
    System.exit(Worker.run("javac_check", List.of(args), JavacCheck::check));
  }
}
