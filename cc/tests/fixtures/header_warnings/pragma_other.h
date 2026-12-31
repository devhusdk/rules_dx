#pragma once

#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wunused-variable" // the fixture needs it
inline int warned(int other) {
  int unused;
  return 42;
}
#pragma GCC diagnostic pop
