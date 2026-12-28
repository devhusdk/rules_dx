@0xa3f1c2d4e5b60722;

using Cxx = import "/capnp/c++.capnp";
using Java = import "/capnp/java.capnp";
$Cxx.namespace("dx::mp");
$Java.package("dx.mp");
$Java.outerClassname("ProxySchema");

using Types = import "types.capnp";

struct Context {
  thread @0 :Types.Thread;
}
