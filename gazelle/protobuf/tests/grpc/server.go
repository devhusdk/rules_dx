package main

import (
	"context"
	"fmt"
	"net"

	"google.golang.org/grpc"

	pb "example.com/grpc_test"
)

type greeter struct {
	pb.UnimplementedGreeterServiceServer
}

func (greeter) SayHello(_ context.Context, req *pb.SayHelloRequest) (*pb.SayHelloResponse, error) {
	return &pb.SayHelloResponse{Message: "hello " + req.GetName()}, nil
}

func main() {
	lis, err := new(net.ListenConfig).Listen(context.Background(), "tcp", "127.0.0.1:0")
	if err != nil {
		panic(err)
	}
	addr, ok := lis.Addr().(*net.TCPAddr)
	if !ok {
		panic("listener address is not TCP")
	}
	fmt.Println(addr.Port)
	s := grpc.NewServer()
	pb.RegisterGreeterServiceServer(s, greeter{})
	if serveErr := s.Serve(lis); serveErr != nil {
		panic(serveErr)
	}
}
