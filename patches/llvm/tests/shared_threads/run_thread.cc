#include "patches/llvm/tests/shared_threads/run_thread.h"

#include <thread>

int RunThread() {
  int status = 1;
  std::thread worker([&status] { status = 0; });
  worker.join();
  return status;
}
