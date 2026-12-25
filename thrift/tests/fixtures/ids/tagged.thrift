namespace cpp dx.ids
namespace java dx.ids

include "thrift/tests/fixtures/ids/ids.thrift"

struct Tagged {
  1: ids.Id id,
  2: list<uuid> others,
}
