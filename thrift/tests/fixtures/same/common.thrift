namespace cpp dx.same

include "thrift/tests/fixtures/same/a/v1/common.thrift"

struct Point {
  1: string label,
}

struct Pair {
  1: Point own,
  2: common.Point included,
}
