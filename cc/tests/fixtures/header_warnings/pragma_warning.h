#pragma once

#if defined(_MSC_VER) && !defined(__clang__)
#pragma warning(push)
#pragma warning(disable : 4101) // the fixture needs it
#else
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wunused-variable" // the fixture needs it
#endif
inline int warned() {
  int unused;
  return 42;
}
#if defined(_MSC_VER) && !defined(__clang__)
#pragma warning(pop)
#else
#pragma GCC diagnostic pop
#endif
