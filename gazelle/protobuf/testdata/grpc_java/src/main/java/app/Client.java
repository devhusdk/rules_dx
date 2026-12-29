package app;

import api.GreeterGrpc;
import api.GreeterOuterClass.HelloReply;

public final class Client {
  private GreeterGrpc.GreeterStub stub;
  private HelloReply reply;
}
