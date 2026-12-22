package flatbuffers.tests;

import com.google.flatbuffers.FlatBufferBuilder;
import dx.chain.B;
import dx.chain.C;
import java.nio.ByteBuffer;

/** Uses structs that reach a schema through relative includes. */
public final class JavaRelativeIncludeTest {
  private JavaRelativeIncludeTest() {}

  /** Writes and reads the innermost struct. */
  public static void main(final String[] args) {
    final int value = 7;
    final FlatBufferBuilder builder = new FlatBufferBuilder(64);
    C.startC(builder);
    C.addB(builder, B.createB(builder, value));
    builder.finish(C.endC(builder));

    final C read = C.getRootAsC(ByteBuffer.wrap(builder.sizedByteArray()));
    if (read.b().a().x() != value) {
      throw new AssertionError("relative include mismatch");
    }
  }
}
