package capnproto.tests;

import dx.api.KindSchema;
import dx.api.ShapeSchema;
import java.io.IOException;
import java.nio.ByteBuffer;
import org.capnproto.ArrayOutputStream;
import org.capnproto.MessageBuilder;
import org.capnproto.MessageReader;
import org.capnproto.Serialize;

/** Round-trips Cap'n Proto messages. */
public final class JavaRoundtripTest {
  private JavaRoundtripTest() {}

  /** Runs the round trip. */
  public static void main(final String[] args) throws IOException {
    final MessageBuilder message = new MessageBuilder();
    final ShapeSchema.Shape.Builder shape = message.initRoot(ShapeSchema.Shape.factory);
    shape.setName("circle");
    shape.initOrigin().setX(1.5F);
    shape.getOrigin().setY(-2.0F);
    shape.setKind(KindSchema.Kind.SQUARE);

    final ByteBuffer bytes =
        ByteBuffer.allocate((int) Serialize.computeSerializedSizeInWords(message) * 8);
    Serialize.write(new ArrayOutputStream(bytes), message);
    bytes.rewind();

    final MessageReader reader = Serialize.read(bytes);
    final ShapeSchema.Shape.Reader read = reader.getRoot(ShapeSchema.Shape.factory);
    if (!read.getName().toString().equals("circle")
        || Float.compare(read.getOrigin().getX(), 1.5F) != 0
        || Float.compare(read.getOrigin().getY(), -2.0F) != 0
        || read.getKind() != KindSchema.Kind.SQUARE) {
      throw new AssertionError("round trip mismatch");
    }
  }
}
