package capnproto.tests;

import dx.example.CalculatorSchema;
import dx.mp.ProxySchema;
import dx.unit.UnitSchema;
import java.io.IOException;
import java.nio.ByteBuffer;
import org.capnproto.ArrayOutputStream;
import org.capnproto.MessageBuilder;
import org.capnproto.Serialize;

/** Round-trips messages of schemas imported below a stripped prefix. */
public final class JavaStripImportPrefixTest {
  private JavaStripImportPrefixTest() {}

  /** Runs the round trip. */
  public static void main(final String[] args) throws IOException {
    final MessageBuilder message = new MessageBuilder();
    final CalculatorSchema.Request.Builder request =
        message.initRoot(CalculatorSchema.Request.factory);
    final ProxySchema.Context.Builder context = request.initContext();
    context.initThread().setId(7);
    request.setUnit(UnitSchema.Unit.SECOND);

    final ByteBuffer bytes =
        ByteBuffer.allocate((int) Serialize.computeSerializedSizeInWords(message) * 8);
    Serialize.write(new ArrayOutputStream(bytes), message);
    bytes.rewind();

    final CalculatorSchema.Request.Reader read =
        Serialize.read(bytes).getRoot(CalculatorSchema.Request.factory);
    if (read.getContext().getThread().getId() != 7 || read.getUnit() != UnitSchema.Unit.SECOND) {
      throw new AssertionError("round trip mismatch");
    }
  }
}
