#define GREET_BUILDING
#include "greet.hpp"

#include <string>

std::string dx_greet_dll(const std::string &name) { return "dll " + name; }

unsigned long dx_greet_dll_msc_full_ver() { return _MSC_FULL_VER; }
