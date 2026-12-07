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
  private static final class GreeterImpl extends GreeterServiceGrpc.GreeterServiceImplBase {
    @Override
    public void sayHello(final SayHelloRequest req, final StreamObserver<SayHelloResponse> out) {
      out.onNext(SayHelloResponse.newBuilder().setMessage("hello " + req.getName()).build());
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
      final SayHelloResponse reply =
          GreeterServiceGrpc.newBlockingStub(channel)
              .sayHello(SayHelloRequest.newBuilder().setName("world").build());
      assertEquals("hello world", reply.getMessage());
    } finally {
      channel.shutdownNow();
      server.shutdownNow();
    }
  }
}
