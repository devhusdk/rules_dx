#include <windows.h>

#include <appmodel.h>
#include <basetsd.h>
#include <libloaderapi.h>
#include <minwindef.h>
#include <stddef.h>
#include <stdio.h>
#include <string.h>
#include <wchar.h>
#include <winerror.h>

#include "greet.h"

enum {
  kPathSlack = 64,
  kLineChars = 256,
  kNameChars = 128,
};

static int exe_dir(char *out, DWORD size) {
  DWORD length = GetModuleFileNameA(NULL, out, size);
  if (length == 0 || length >= size) {
    return 0;
  }
  char *slash = strrchr(out, '\\');
  if (slash == NULL) {
    return 0;
  }
  *slash = '\0';
  return 1;
}

int main(void) {
  char dir[MAX_PATH];
  if (!exe_dir(dir, MAX_PATH)) {
    (void)fprintf(stderr, "dxmsix: cannot locate the executable\n");
    return 2;
  }
  char path[MAX_PATH + kPathSlack];
  (void)snprintf(path, sizeof path, "%s\\share\\greeting.txt", dir);
  FILE *file = fopen(path, "r");
  if (file == NULL) {
    (void)fprintf(stderr, "dxmsix: missing resource %s\n", path);
    return 3;
  }
  char line[kLineChars];
  if (fgets(line, sizeof line, file) == NULL) {
    (void)fprintf(stderr, "dxmsix: empty resource %s\n", path);
    (void)fclose(file);
    return 4;
  }
  (void)fclose(file);
  (void)printf("resource=%s", line);
  (void)printf("library=%s\n", greet_line());
  wchar_t name[kNameChars];
  UINT32 count = kNameChars;
  if (GetCurrentPackageFullName(&count, name) == ERROR_SUCCESS) {
    (void)printf("package=%ls\n", name);
  } else {
    (void)printf("package=none\n");
  }
#ifdef DX_CONSUMER_PROBE
  (void)printf("probe=on\n");
#else
  (void)printf("probe=off\n");
#endif
  return 0;
}
