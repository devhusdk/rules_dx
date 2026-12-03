# Copyright 2026 devhusdk
"""Greeting round-trip helper."""

from api.v1 import greeting_pb2


def round_trip(name: str, times: int) -> greeting_pb2.Greeting:
    """Serialize and parse a greeting, returning the parsed message."""
    data = greeting_pb2.Greeting(name=name, times=times).SerializeToString()
    return greeting_pb2.Greeting.FromString(data)
