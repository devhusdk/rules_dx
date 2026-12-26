#include "core/quality/testdata/real_clean_cpp.h"

#include <cstdio>

int greet_cpp() { return std::puts("hello") < 0 ? 1 : 0; }
