@0xa3f1c2d4e5b60733;

using Cxx = import "/capnp/c++.capnp";
using Java = import "/capnp/java.capnp";
$Cxx.namespace("dx::unit");
$Java.package("dx.unit");
$Java.outerClassname("UnitSchema");

enum Unit {
  meter @0;
  second @1;
}
