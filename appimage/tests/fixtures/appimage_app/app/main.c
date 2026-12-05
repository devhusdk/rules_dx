#include <stdio.h>
#include <stdlib.h>

#include "greet.h"

enum { PATH_CAPACITY = 4096, LINE_CAPACITY = 256 };

int main(void) {
  const char *appdir = getenv("APPDIR");
  if (appdir == NULL) {
    (void)fprintf(stderr, "dxappimage: APPDIR is not set\n");
    return 2;
  }
  char path[PATH_CAPACITY];
  (void)snprintf(path, sizeof path, "%s/usr/share/dxappimage/greeting.txt",
                 appdir);
  FILE *file = fopen(path, "r");
  if (file == NULL) {
    (void)fprintf(stderr, "dxappimage: missing resource %s\n", path);
    return 3;
  }
  char line[LINE_CAPACITY];
  if (fgets(line, sizeof line, file) == NULL) {
    (void)fprintf(stderr, "dxappimage: empty resource %s\n", path);
    (void)fclose(file);
    return 4;
  }
  (void)fclose(file);
  (void)printf("resource=%s", line);
  (void)printf("library=%s\n", greet_line());
#ifdef DX_CONSUMER_PROBE
  (void)printf("probe=on\n");
#else
  (void)printf("probe=off\n");
#endif
  return 0;
}
