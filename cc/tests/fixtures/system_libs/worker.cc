#include "cc/tests/fixtures/system_libs/worker.h"

#include <thread>

bool RunsThread() {
  bool ran = false;
  std::thread worker([&ran] { ran = true; });
  worker.join();
  return ran;
}
