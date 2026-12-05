import dx.avro.Point;
import dx.avro.Ring;
import dx.test.Base;
import dx.test.Ping;
import dx.test.Shape;
import java.io.ByteArrayOutputStream;
import org.apache.avro.io.BinaryDecoder;
import org.apache.avro.io.BinaryEncoder;
import org.apache.avro.io.DecoderFactory;
import org.apache.avro.io.EncoderFactory;
import org.apache.avro.specific.SpecificDatumReader;
import org.apache.avro.specific.SpecificDatumWriter;

/** Round-trips Avro records. */
public final class RoundtripTest {
  private RoundtripTest() {}

  /** Runs the round trip. */
  public static void main(String[] args) throws Exception {
    Shape shape = Shape.newBuilder().setName("circle").setBase(new Base(7L)).build();
    ByteArrayOutputStream out = new ByteArrayOutputStream();
    BinaryEncoder encoder = EncoderFactory.get().binaryEncoder(out, null);
    new SpecificDatumWriter<Shape>(Shape.class).write(shape, encoder);
    encoder.flush();

    BinaryDecoder decoder = DecoderFactory.get().binaryDecoder(out.toByteArray(), null);
    Shape read = new SpecificDatumReader<Shape>(Shape.class).read(null, decoder);
    if (!read.getName().toString().equals("circle") || read.getBase().getId() != 7L) {
      throw new AssertionError("round trip mismatch");
    }
    if (!Ping.newBuilder().setNote("hi").build().getNote().toString().equals("hi")) {
      throw new AssertionError("avdl record mismatch");
    }
    Ring ring = Ring.newBuilder().setCenter(new Point(3, -4)).setRadius(9).build();
    ByteArrayOutputStream ringOut = new ByteArrayOutputStream();
    BinaryEncoder ringEncoder = EncoderFactory.get().binaryEncoder(ringOut, null);
    new SpecificDatumWriter<Ring>(Ring.class).write(ring, ringEncoder);
    ringEncoder.flush();
    BinaryDecoder ringDecoder = DecoderFactory.get().binaryDecoder(ringOut.toByteArray(), null);
    Ring ringRead = new SpecificDatumReader<Ring>(Ring.class).read(null, ringDecoder);
    if (ringRead.getCenter().getX() != 3
        || ringRead.getCenter().getY() != -4
        || ringRead.getRadius() != 9) {
      throw new AssertionError("avdl import mismatch");
    }
  }
}
