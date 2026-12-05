package example.grpcjava;

import static org.junit.Assert.assertEquals;

import io.grpc.ManagedChannel;
import io.grpc.Server;
import io.grpc.inprocess.InProcessChannelBuilder;
import io.grpc.inprocess.InProcessServerBuilder;
import io.grpc.stub.StreamObserver;
import java.io.IOException;
import org.junit.Test;

/** Exercises the generated Greeter service. */
public class GreeterTest {
  /** In-process greeter implementation. */
  private static final class GreeterImpl extends GreeterGrpc.GreeterImplBase {
    @Override
    public void sayHello(final HelloRequest req, final StreamObserver<HelloReply> out) {
      out.onNext(HelloReply.newBuilder().setMessage("hello " + req.getName()).build());
      out.onCompleted();
    }
  }

  /** Calls the service over an in-process channel. */
  @Test
  public void sayHello() throws IOException {
    final Server server =
        InProcessServerBuilder.forName("greeter")
            .directExecutor()
            .addService(new GreeterImpl())
            .build()
            .start();
    final ManagedChannel channel =
        InProcessChannelBuilder.forName("greeter").directExecutor().build();
    try {
      final HelloReply reply =
          GreeterGrpc.newBlockingStub(channel)
              .sayHello(HelloRequest.newBuilder().setName("world").build());
      assertEquals("hello world", reply.getMessage());
    } finally {
      channel.shutdownNow();
      server.shutdownNow();
    }
  }
}
