package execlevel;

import java.util.stream.Stream;

public final class Probe {
  private Probe() {}

  public static void main(String[] args) {
    System.out.println(Stream.of("a", "b").toList());
  }
}
