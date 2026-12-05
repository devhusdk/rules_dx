"""Tests for generated gRPC stubs talking to a Go server."""

import os
import subprocess

import grpc
from grpc_test.stripped.v1 import ping_pb2_grpc

from gazelle.protobuf.tests.grpc.v1 import (
    echo_pb2_grpc,
    greeter_pb2,
    greeter_pb2_grpc,
)


def test_unary_call_to_go_server() -> None:
    """Call the Go greeter server through the generated stub."""
    with subprocess.Popen(
        [os.environ["GREETER_SERVER"]], stdout=subprocess.PIPE, text=True
    ) as server:
        try:
            assert server.stdout is not None
            port = int(server.stdout.readline())
            with grpc.insecure_channel(f"127.0.0.1:{port}") as channel:
                stub = greeter_pb2_grpc.GreeterServiceStub(channel)
                reply = stub.SayHello(
                    greeter_pb2.SayHelloRequest(name="dx"), timeout=30
                )
        finally:
            server.kill()
    assert reply.message == "hello dx"


def test_stubs_from_subdir_and_stripped_protos() -> None:
    """Build stubs from a proto subdirectory and from stripped import paths."""
    with grpc.insecure_channel("127.0.0.1:0") as channel:
        assert echo_pb2_grpc.EchoServiceStub(channel).Say
        assert ping_pb2_grpc.PingServiceStub(channel).Send
