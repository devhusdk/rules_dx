#include <exception>
#include <iostream>
#include <string>

#include "add.h"
#include "greet.hpp"

#ifndef _MSC_VER
#error "expected MSVC"
#endif

#ifdef __clang__
constexpr bool kBuiltByClang = true;
#else
constexpr bool kBuiltByClang = false;
#endif

int main() {
  try {
    if (kBuiltByClang) {
      std::cerr << "expected cl.exe, not clang\n";
      return 1;
    }
    std::cout << "_MSC_FULL_VER=" << _MSC_FULL_VER << '\n';
    if (dx_greet_dll_msc_full_ver() != _MSC_FULL_VER) {
      std::cerr << "dll compiler differs\n";
      return 1;
    }
    if (dx_greet_dll("a") != "dll a" || dx_greet_static("a") != "hello a!") {
      return 1;
    }
    return dx_add(1, 2) == 3 ? 0 : 1;
  } catch (const std::exception &) {
    return 1;
  }
}
