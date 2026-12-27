#include <string>

extern "C" int greeting_length(const char *text) {
  return static_cast<int>(std::string(text).append("!").size());
}
