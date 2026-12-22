#include <string_view>

#include "spaced.h"

int main() {
  constexpr std::string_view kPropagated = DX_SPACED_DEFINE;
  const bool holds = DxSpacedCopt() == "c \"d\"" &&
                     DxSpacedDefine() == "a \"b\"" && kPropagated == "a \"b\"";
  return holds ? 0 : 1;
}
