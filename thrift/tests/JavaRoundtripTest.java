package thrift.tests;

import dx.api.Color;
import dx.api.Shape;
import dx.base.Point;
import org.apache.thrift.TDeserializer;
import org.apache.thrift.TSerializer;
import org.apache.thrift.protocol.TBinaryProtocol;

/** Round-trips Thrift structs. */
public final class JavaRoundtripTest {
  private JavaRoundtripTest() {}

  /** Runs the round trip. */
  public static void main(final String[] args) throws Exception {
    final Shape shape = new Shape();
    shape.setName("circle");
    shape.setOrigin(new Point());
    shape.getOrigin().setX(1.5);
    shape.getOrigin().setY(-2.0);
    shape.setTint(Color.BLUE);

    final byte[] bytes = new TSerializer(new TBinaryProtocol.Factory()).serialize(shape);
    final Shape read = new Shape();
    new TDeserializer(new TBinaryProtocol.Factory()).deserialize(read, bytes);
    if (!read.getName().equals("circle")
        || read.getOrigin().getX() != 1.5
        || read.getOrigin().getY() != -2.0
        || read.getTint() != Color.BLUE) {
      throw new AssertionError("round trip mismatch");
    }
  }
}
