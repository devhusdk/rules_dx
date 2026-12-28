"""Tests for a gRPC stub generated from a proto in another package."""

import grpc
from fixture.v1 import account_pb2, account_pb2_grpc
from gazelle.protobuf.tests.roundtrip.api.v1 import user_pb2


def test_stub_uses_messages_from_a_third_package() -> None:
    """Build the stub and a response that holds a message from a third package."""
    response = account_pb2.GetAccountResponse(owner=user_pb2.User(name="dx"))
    decoded = account_pb2.GetAccountResponse.FromString(response.SerializeToString())
    assert decoded.owner.name == "dx"
    with grpc.insecure_channel("127.0.0.1:0") as channel:
        assert account_pb2_grpc.AccountServiceStub(channel).GetAccount
