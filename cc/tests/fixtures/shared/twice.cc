#include "cc/tests/fixtures/shared/twice.h"
#include "cc/tests/fixtures/shared/greet.h"

extern "C" int dx_greet_twice(int value) { return dx_greet_add(value, value); }
