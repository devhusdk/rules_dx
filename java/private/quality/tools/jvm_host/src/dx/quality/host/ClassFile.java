package dx.quality.host;

import java.io.ByteArrayOutputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;

/** A class file as its constant pool, which names each method the class calls once. */
final class ClassFile {
  /** Where the file holds the number after its last constant's. */
  private static final int COUNT = 8;

  /** Where the first constant starts. */
  private static final int FIRST = 10;

  /** The kind of a text constant. */
  private static final int UTF8 = 1;

  /** The kind of a class constant. */
  private static final int CLASS = 7;

  /** The kind of a method constant. */
  private static final int METHOD = 10;

  /** The kind of a constant that holds a method's name and type. */
  private static final int SIGNATURE = 12;

  /** The kind of a long constant, which takes up two constant numbers. */
  private static final int LONG = 5;

  /** The kind of a double constant, which takes up two constant numbers. */
  private static final int DOUBLE = 6;

  /** The bytes that follow the kind of a constant, by kind; a text constant's text comes on top. */
  private static final int[] SIZES = {
    0, 2, 0, 4, 4, 8, 8, 2, 2, 4, 4, 4, 4, 0, 0, 3, 2, 4, 4, 2, 2,
  };

  /** The class file. */
  private final ByteBuffer file;

  /** Where each constant starts, by its number; 0 where a number names none. */
  private final int[] starts;

  /** Where the last constant ends. */
  private final int end;

  private ClassFile(final byte[] bytes) {
    file = ByteBuffer.wrap(bytes);
    starts = new int[number(COUNT)];
    int start = FIRST;
    int constant = 1;
    while (constant < starts.length) {
      starts[constant] = start;
      final int kind = file.get(start);
      constant += kind == LONG || kind == DOUBLE ? 2 : 1;
      start += 1 + SIZES[kind] + (kind == UTF8 ? number(start + 1) : 0);
    }
    end = start;
  }

  /**
   * The class file {@code bytes} with its calls of the static method {@code owner.name} of {@code
   * type} made to {@code target.targetName} instead.
   */
  static byte[] rebound(
      final byte[] bytes,
      final String owner,
      final String name,
      final String type,
      final String target,
      final String targetName)
      throws IOException {
    final ClassFile file = new ClassFile(bytes);
    final int method = file.find(owner, name, type);
    return method == 0 ? bytes : file.withTarget(method, target, targetName);
  }

  /** The number of the constant that names a method, or 0 when there is none. */
  private int find(final String owner, final String name, final String type) {
    for (int constant = 1; constant < starts.length; constant++) {
      final int start = starts[constant];
      if (start != 0 && file.get(start) == METHOD) {
        final int signature = starts[number(start + 3)];
        if (name.equals(text(signature + 1))
            && type.equals(text(signature + 3))
            && owner.equals(text(starts[number(start + 1)] + 1))) {
          return constant;
        }
      }
    }
    return 0;
  }

  /** The class file with {@code method} moved to new constants for {@code target.name}. */
  private byte[] withTarget(final int method, final String target, final String name)
      throws IOException {
    final byte[] old = file.array();
    final int owner = starts[method] + 1;
    final int type = number(starts[number(owner + 2)] + 3);
    final ByteArrayOutputStream bytes = new ByteArrayOutputStream(old.length);
    try (DataOutputStream out = new DataOutputStream(bytes)) {
      out.write(old, 0, COUNT);
      out.writeShort(starts.length + 4);
      out.write(old, FIRST, owner - FIRST);
      out.writeShort(starts.length);
      out.writeShort(starts.length + 2);
      out.write(old, owner + 4, end - owner - 4);
      out.writeByte(CLASS);
      out.writeShort(starts.length + 1);
      out.writeByte(UTF8);
      out.writeUTF(target);
      out.writeByte(SIGNATURE);
      out.writeShort(starts.length + 3);
      out.writeShort(type);
      out.writeByte(UTF8);
      out.writeUTF(name);
      out.write(old, end, old.length - end);
    }
    return bytes.toByteArray();
  }

  private int number(final int start) {
    return Short.toUnsignedInt(file.getShort(start));
  }

  /** The text constant whose number is at {@code start}. */
  private String text(final int start) {
    final int found = starts[number(start)];
    return new String(file.array(), found + 3, number(found + 1), StandardCharsets.UTF_8);
  }
}
