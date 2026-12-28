#include "cc/tests/fixtures/system_libs/posix.h"

#include <stdio.h>

int main(void) {
  if (!detaches_itself()) {
    return puts("pthread_detach did not detach the thread");
  }
  if (!opens_itself()) {
    return puts("dlopen did not open the program");
  }
  if (!misses_shared_memory()) {
    return puts("shm_open did not report a missing object");
  }
  return 0;
}
