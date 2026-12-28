#include "twice.h"

#ifdef _WIN32
int twice(int value) { return 2 * value; }
#else
#include <dlfcn.h>
#include <stddef.h>

int twice(int value) {
  void *program = dlopen(NULL, RTLD_LAZY);
  if (program == NULL) {
    return value;
  }
  return dlclose(program) == 0 ? 2 * value : value;
}
#endif
