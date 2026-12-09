package dx.quality.kotlinc;

import dx.quality.worker.Worker;
import java.util.List;

public final class Main {
  private Main() {}

  public static void main(final String[] args) {
    System.exit(Worker.run("kotlinc_check", List.of(args), KotlincCheck::check));
  }
}
