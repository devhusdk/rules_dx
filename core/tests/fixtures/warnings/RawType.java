package warnings;

import java.util.ArrayList;
import java.util.List;

final class RawType {
  private RawType() {}

  static int size() {
    final List raw = new ArrayList<String>();
    return raw.size();
  }
}
