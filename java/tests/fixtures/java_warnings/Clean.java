package warnings;

import java.util.List;

/** Compiles without warnings. */
public final class Clean {
  List<Integer> items() {
    return List.of(1);
  }
}
