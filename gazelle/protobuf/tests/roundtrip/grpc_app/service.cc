#include "gazelle/protobuf/tests/roundtrip/grpc_app/service.h"

#include "greeter/v1/greeter.grpc.pb.h"

const char *GreeterServiceName() {
  return greeter::v1::GreeterService::service_full_name();
}
