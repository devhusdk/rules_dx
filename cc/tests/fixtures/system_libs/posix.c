#include "cc/tests/fixtures/system_libs/posix.h"

#include <dlfcn.h>
#include <fcntl.h>
#include <pthread.h>
#include <stdbool.h>
#include <stddef.h>
#include <sys/mman.h>

bool detaches_itself(void) {
  return (bool)(pthread_detach(pthread_self()) == 0);
}

bool opens_itself(void) {
  void *self = dlopen(NULL, RTLD_NOW);
  return (bool)(self != NULL && dlclose(self) == 0);
}

bool misses_shared_memory(void) {
  return (bool)(shm_open("/dx_system_libs_missing", O_RDONLY, 0) == -1);
}
