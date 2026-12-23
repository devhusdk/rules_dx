package dx.quality.host;

import java.io.IOException;
import java.util.ArrayList;
import java.util.List;

/** Where a class file names a type to create an object of it or to extend it. */
final class Creations {
  /** The kind of a method constant. */
  private static final int METHOD = 10;

  /** The name of a constructor. */
  private static final String CONSTRUCTOR = "<init>";

  /** The name of the attribute that holds a method's instructions. */
  private static final String CODE = "Code";

  /** The class file. */
  private final ClassFile file;

  /** The type, as class files spell it. */
  private final String type;

  /** Where the class file holds the number of the type's class constant. */
  private final List<Integer> uses = new ArrayList<>();

  private Creations(final ClassFile file, final String type) {
    this.file = file;
    this.type = type;
  }

  /**
   * The class file {@code bytes} with every {@code new type(...)} made a {@code new target(...)},
   * where {@code target} extends {@code type}. A class that extends {@code type} extends {@code
   * target} instead.
   */
  static byte[] moved(final byte[] bytes, final String type, final String target)
      throws IOException {
    final Creations creations = new Creations(new ClassFile(bytes), type);
    creations.constructors();
    if (creations.uses.isEmpty()) {
      return bytes;
    }
    final int parent = creations.file.end + 4;
    if (creations.names(parent)) {
      creations.uses.add(parent);
    }
    final int interfaces = creations.file.end + 6;
    final int fields = interfaces + 2 + 2 * creations.file.number(interfaces);
    creations.members(creations.members(fields));
    return creations.file.withClass(creations.uses, target);
  }

  /** Reads the constants that name a constructor. */
  private void constructors() {
    for (final int start : file.starts) {
      if (start != 0
          && file.bytes.get(start) == METHOD
          && names(start + 1)
          && file.text(file.starts[file.number(start + 3)] + 1).equals(CONSTRUCTOR)) {
        uses.add(start + 1);
      }
    }
  }

  /** Reads the fields or methods whose table is at {@code table}; returns the table's end. */
  private int members(final int table) {
    int at = table + 2;
    for (int member = 0; member < file.number(table); member++) {
      at = attributes(at + 6);
    }
    return at;
  }

  /** Reads the attributes whose table is at {@code table}; returns the table's end. */
  private int attributes(final int table) {
    int at = table + 2;
    for (int attribute = 0; attribute < file.number(table); attribute++) {
      if (file.text(at).equals(CODE)) {
        instructions(at + 14);
      }
      at += 6 + file.bytes.getInt(at + 2);
    }
    return at;
  }

  /** Reads the instructions that start at {@code start}. */
  private void instructions(final int start) {
    for (final int created : Instructions.created(file.bytes, start)) {
      if (names(created)) {
        uses.add(created);
      }
    }
  }

  /** Whether the class constant whose number is at {@code start} names the type. */
  private boolean names(final int start) {
    final int found = file.starts[file.number(start)];
    return found != 0 && file.text(found + 1).equals(type);
  }
}
