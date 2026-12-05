#include <memory>
#include <string>

#include <grpcpp/grpcpp.h>
#include <grpcpp/support/status.h>
#include <gtest/gtest.h>

#include "greeter/v1/greeter.grpc.pb.h"
#include "greeter/v1/greeter.pb.h"

namespace {

class GreeterImpl final : public greeter::v1::GreeterService::Service {
public:
  grpc::Status SayHello(grpc::ServerContext * /*context*/,
                        const greeter::v1::SayHelloRequest *request,
                        greeter::v1::SayHelloResponse *reply) override {
    reply->set_message("hello " + request->name());
    return grpc::Status::OK;
  }
};

TEST(GreeterTest, InProcessCall) {
  GreeterImpl service;
  grpc::ServerBuilder builder;
  builder.RegisterService(&service);
  std::unique_ptr<grpc::Server> server = builder.BuildAndStart();
  ASSERT_NE(server, nullptr);

  auto stub = greeter::v1::GreeterService::NewStub(
      server->InProcessChannel(grpc::ChannelArguments()));
  greeter::v1::SayHelloRequest request;
  request.set_name("dx");
  greeter::v1::SayHelloResponse reply;
  grpc::ClientContext context;
  ASSERT_TRUE(stub->SayHello(&context, request, &reply).ok());
  EXPECT_EQ(reply.message(), "hello dx");
  server->Shutdown();
}

} // namespace
