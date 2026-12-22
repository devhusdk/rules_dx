namespace cpp dx.api
namespace java dx.api

include "thrift/tests/fixtures/api/color.thrift"
include "thrift/tests/fixtures/base/common.thrift"

struct Shape {
  1: string name,
  2: common.Point origin,
  3: color.Color tint,
}

service Shapes {
  Shape get(1: string name),
}
