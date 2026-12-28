@0xa3f1c2d4e5b60744;

using Cxx = import "/capnp/c++.capnp";
using Java = import "/capnp/java.capnp";
$Cxx.namespace("dx::example");
$Java.package("dx.example");
$Java.outerClassname("CalculatorSchema");

using Proxy = import "/mp/proxy.capnp";
using Unit = import "/unit/unit.capnp";

struct Request {
  context @0 :Proxy.Context;
  unit @1 :Unit.Unit;
}
