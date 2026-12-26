package flatbuffers.tests;

import com.google.flatbuffers.FlatBufferBuilder;
import dx.api.Shape;
import dx.base.Point;
import java.nio.ByteBuffer;

/** Round-trips FlatBuffers tables. */
public final class JavaRoundtripTest {
  private JavaRoundtripTest() {}

  /** Runs the round trip. */
  public static void main(final String[] args) {
    final FlatBufferBuilder builder = new FlatBufferBuilder(64);
    final int name = builder.createString("circle");
    Shape.startShape(builder);
    Shape.addName(builder, name);
    Shape.addOrigin(builder, Point.createPoint(builder, 1.5F, -2.0F));
    builder.finish(Shape.endShape(builder));

    final Shape shape = Shape.getRootAsShape(ByteBuffer.wrap(builder.sizedByteArray()));
    if (!shape.name().equals("circle")
        || Float.compare(shape.origin().x(), 1.5F) != 0
        || Float.compare(shape.origin().y(), -2.0F) != 0) {
      throw new AssertionError("round trip mismatch");
    }
  }
}
