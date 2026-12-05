#include <stdio.h>
#include <stdlib.h>

#include "greet.h"

enum { PATH_CAPACITY = 4096, LINE_CAPACITY = 256 };

int main(void) {
  const char *appdir = getenv("APPDIR");
  if (appdir == NULL) {
    (void)fprintf(stderr, "dxhello: APPDIR is not set\n");
    return 2;
  }
  char path[PATH_CAPACITY];
  (void)snprintf(path, sizeof path,
                 "%s/usr/share/dxhello/fixtures/dxhello/greeting.txt", appdir);
  FILE *file = fopen(path, "r");
  if (file == NULL) {
    (void)fprintf(stderr, "dxhello: missing resource %s\n", path);
    return 3;
  }
  char line[LINE_CAPACITY];
  if (fgets(line, sizeof line, file) == NULL) {
    (void)fprintf(stderr, "dxhello: empty resource %s\n", path);
    (void)fclose(file);
    return 4;
  }
  (void)fclose(file);
  (void)printf("%s", line);
  (void)printf("%s\n", dx_greeting());
  (void)printf("appdir=%s\n", appdir);
  return 0;
}
