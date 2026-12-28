@0xa3f1c2d4e5b60711;

using Cxx = import "/capnp/c++.capnp";
using Java = import "/capnp/java.capnp";
$Cxx.namespace("dx::mp");
$Java.package("dx.mp");
$Java.outerClassname("TypesSchema");

struct Thread {
  id @0 :UInt32;
}
