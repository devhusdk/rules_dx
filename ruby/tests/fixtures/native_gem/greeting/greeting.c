#include "ruby/tests/fixtures/native_gem/greeting/greeting.h"

#include "ruby/tests/fixtures/native_gem/greeting/greeted.h"

const char *greeting(void) { return greeted(); }
