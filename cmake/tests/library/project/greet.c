#include "cmake_greet.h"

#include <string.h>

int greet_length(const char *name) {
  return (int)(strlen("Hello, ") + strlen(name));
}
