#include "twice.h"

#include <dlfcn.h>
#include <stddef.h>

int twice(int value) {
  void *program = dlopen(NULL, RTLD_LAZY);
  if (program == NULL) {
    return value;
  }
  return dlclose(program) == 0 ? 2 * value : value;
}
