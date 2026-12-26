namespace cpp dx.same

include "thrift/tests/fixtures/same/a/v1/common.thrift"
include "thrift/tests/fixtures/same/b/v1/common.thrift"

struct User {
  1: common.Point point,
  2: common.Size size,
}

service Api extends common.Health {
  common.Size measure(1: common.Point point),
}
