package dx.quality.host;

import java.nio.ByteBuffer;
import java.util.ArrayList;
import java.util.List;

/** The instructions of a method in a class file. */
final class Instructions {
  /** The instruction that creates an object. */
  private static final int NEW = 187;

  /** The instruction that jumps by a table with a target for each number of a range. */
  private static final int TABLE_SWITCH = 170;

  /** The instruction that jumps by a table of numbers and their targets. */
  private static final int LOOKUP_SWITCH = 171;

  /** The instruction that widens the operands of the one after it. */
  private static final int WIDE = 196;

  /** The instruction that adds to a variable, which has two operands to widen. */
  private static final int INCREMENT = 132;

  /** The size of each instruction, by its number; 0 where its operands decide it. */
  private static final String SIZES =
      "1".repeat(16)
          + "2323322222"
          + "1".repeat(28)
          + "22222"
          + "1".repeat(73)
          + "3"
          + "1".repeat(20)
          + "3".repeat(16)
          + "200"
          + "1".repeat(6)
          + "3".repeat(7)
          + "5532311331104"
          + "3355";

  private Instructions() {}

  /**
   * Where the code that starts at {@code code} in {@code file}, after its total size, holds the
   * number of a class to create an object of it.
   */
  static List<Integer> created(final ByteBuffer file, final int code) {
    final List<Integer> uses = new ArrayList<>();
    final int end = code + file.getInt(code - 4);
    int at = code;
    while (at < end) {
      if (Byte.toUnsignedInt(file.get(at)) == NEW) {
        uses.add(at + 1);
      }
      at += size(file, at, code);
    }
    return uses;
  }

  /** The size of the instruction at {@code at} in the code that starts at {@code code}. */
  private static int size(final ByteBuffer file, final int at, final int code) {
    final int instruction = Byte.toUnsignedInt(file.get(at));
    final int table = at + 4 - (at - code) % 4;
    return switch (instruction) {
      case TABLE_SWITCH -> table + 16 + 4 * (file.getInt(table + 8) - file.getInt(table + 4)) - at;
      case LOOKUP_SWITCH -> table + 8 + 8 * file.getInt(table + 4) - at;
      case WIDE -> Byte.toUnsignedInt(file.get(at + 1)) == INCREMENT ? 6 : 4;
      default -> SIZES.charAt(instruction) - '0';
    };
  }
}
