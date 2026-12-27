package shared_grpc_test

import (
	"context"
	"net"
	"testing"

	"example.com/shared_grpc/greeter"
	"google.golang.org/grpc"
	"google.golang.org/grpc/credentials/insecure"
	"google.golang.org/grpc/test/bufconn"
)

type server struct {
	greeterpb.UnimplementedGreeterServiceServer
}

func (server) SayHello(_ context.Context, req *greeterpb.SayHelloRequest) (*greeterpb.SayHelloResponse, error) {
	return &greeterpb.SayHelloResponse{Message: "hello " + req.GetName()}, nil
}

func TestClientCallsServer(t *testing.T) {
	t.Parallel()
	listener := bufconn.Listen(1 << 16)
	s := grpc.NewServer()
	greeterpb.RegisterGreeterServiceServer(s, server{})
	served := make(chan error, 1)
	go func() { served <- s.Serve(listener) }()

	conn, err := grpc.NewClient(
		"passthrough:///greeter",
		grpc.WithTransportCredentials(insecure.NewCredentials()),
		grpc.WithContextDialer(func(ctx context.Context, _ string) (net.Conn, error) { return listener.DialContext(ctx) }),
	)
	if err != nil {
		t.Fatal(err)
	}
	reply, err := greeterpb.NewGreeterServiceClient(conn).SayHello(t.Context(), &greeterpb.SayHelloRequest{Name: "Ada"})
	if err != nil {
		t.Fatal(err)
	}
	if reply.GetMessage() != "hello Ada" {
		t.Fatalf("GetMessage() = %q, want hello Ada", reply.GetMessage())
	}
	if closeErr := conn.Close(); closeErr != nil {
		t.Fatal(closeErr)
	}
	s.Stop()
	if serveErr := <-served; serveErr != nil {
		t.Fatal(serveErr)
	}
}
