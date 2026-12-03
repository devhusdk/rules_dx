# Copyright 2026 devhusdk
"""Runs grpc_tools protoc with the arguments given on the command line."""

import sys

from grpc_tools import protoc

sys.exit(protoc.main(["protoc", *sys.argv[1:]]))
