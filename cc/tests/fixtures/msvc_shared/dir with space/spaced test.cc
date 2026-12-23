#include <cstdio>
#include <string_view>

#include "spaced.h"

#ifndef _MSC_VER
#error "expected MSVC"
#endif

#ifdef __clang__
#error "expected cl.exe, not clang"
#endif

int main() {
  std::printf("_MSC_FULL_VER=%lu\n", static_cast<unsigned long>(_MSC_FULL_VER));
  constexpr std::string_view kPropagated = DX_SPACED_DEFINE;
  const bool holds = DxSpacedCopt() == "c \"d\"" &&
                     DxSpacedDefine() == "a \"b\"" && kPropagated == "a \"b\"";
  return holds ? 0 : 1;
}
