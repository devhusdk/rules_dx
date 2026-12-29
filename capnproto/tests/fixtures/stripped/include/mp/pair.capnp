@0xa3f1c2d4e5b60755;

using Cxx = import "/capnp/c++.capnp";
using Java = import "/capnp/java.capnp";
$Cxx.namespace("dx::mp");
$Java.package("dx.mp");
$Java.outerClassname("PairSchema");

using Types = import "types.capnp";
using Proxy = import "/mp/proxy.capnp";

struct Pair {
  thread @0 :Types.Thread;
  context @1 :Proxy.Context;
}
