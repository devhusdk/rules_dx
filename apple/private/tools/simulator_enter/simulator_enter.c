#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

enum { usage_error = 2 };

static void stop(const char *what) {
  perror(what);
  _exit(usage_error);
}

// Why: simctl spawn starts a test in the device's data directory and replaces
// its PATH. The variables are removed so that the processes the test starts
// stay where it starts them.
__attribute__((constructor)) static void enter_test(void) {
  const char *path = getenv("DX_SIMULATOR_PATH");
  if (path != NULL && setenv("PATH", path, 1) != 0) {
    stop("PATH");
  }
  const char *directory = getenv("DX_SIMULATOR_DIRECTORY");
  if (directory != NULL && chdir(directory) != 0) {
    stop(directory);
  }
  if (unsetenv("DYLD_INSERT_LIBRARIES") != 0 ||
      unsetenv("DX_SIMULATOR_PATH") != 0 ||
      unsetenv("DX_SIMULATOR_DIRECTORY") != 0) {
    stop("environment");
  }
}
