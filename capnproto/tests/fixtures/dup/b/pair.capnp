@0xc1d2e3f4a5b60718;

using Other = import "../a/common.capnp";
using Own = import "common.capnp";

struct Pair {
  other @0 :Other.A;
  own @1 :Own.B;
}
