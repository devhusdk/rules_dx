package dx.quality.scalac;

import dx.quality.worker.Worker;
import java.util.List;

public final class Main {
  private Main() {}

  public static void main(final String[] args) {
    System.exit(Worker.run("scalac_check", List.of(args), ScalacCheck::check));
  }
}
