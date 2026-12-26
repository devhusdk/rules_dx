namespace cpp dx.track
namespace java dx.track

include "thrift/tests/fixtures/base/common.thrift"

struct Track {
  1: list<common.Point> points,
}
