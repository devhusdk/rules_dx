#include <cstddef>

#include "google/protobuf/port_def.inc"

namespace {

class Base {
public:
  int base = 0;
};

class Derived : public Base {
public:
  int field = 0;
};

static_assert(offsetof(Derived, field) >= sizeof(Base));

} // namespace

#include "google/protobuf/port_undef.inc"
