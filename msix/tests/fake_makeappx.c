#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { kPathMax = 4096, kExitError = 2, kExitMakeAppxFailed = 3 };

static int copy_file(const char *source, const char *target) {
  FILE *input = fopen(source, "rb");
  FILE *output = NULL;
  char buffer[kPathMax];
  size_t count = 0;
  bool failed = false;
  if (!input) {
    return 1;
  }
  output = fopen(target, "wb");
  if (!output) {
    (void)fclose(input);
    return 1;
  }
  while (!failed) {
    count = fread(buffer, 1, sizeof buffer, input);
    if (count > 0 && fwrite(buffer, 1, count, output) != count) {
      failed = true;
    }
    if (count < sizeof buffer) {
      if (ferror(input) != 0) {
        failed = true;
      }
      break;
    }
  }
  if (fclose(input) != 0) {
    failed = true;
  }
  return ((fclose(output) != 0) || failed) ? 1 : 0;
}

static void join(char *dst, size_t size, const char *dir, const char *name) {
  if (snprintf(dst, size, "%s/%s", dir, name) < 0) {
    dst[0] = '\0';
  }
}

static int write_args(const char *path, int argc, char **argv) {
  FILE *args = fopen(path, "wb");
  int index = 0;
  bool failed = false;
  if (!args) {
    return 1;
  }
  for (index = 1; index < argc; index++) {
    if (fprintf(args, "%s\n", argv[index]) < 0) {
      failed = true;
    }
  }
  return ((fclose(args) != 0) || failed) ? 1 : 0;
}

static int write_package(const char *path) {
  FILE *pkg = fopen(path, "wb");
  bool failed = false;
  if (!pkg) {
    return 1;
  }
  failed = fputs("fake package\n", pkg) < 0;
  return ((fclose(pkg) != 0) || failed) ? 1 : 0;
}

int main(int argc, char **argv) {
  const char *capture = getenv("DX_FAKE_CAPTURE");
  const char *fail = getenv("DX_FAKE_MAKEAPPX_FAIL");
  const char *map = NULL;
  const char *out = NULL;
  char path[kPathMax];
  char manifest[kPathMax];
  char src[kPathMax];
  char *slash = NULL;
  int index = 0;
  if (!capture) {
    return kExitError;
  }
  join(path, sizeof path, capture, "args.txt");
  if (write_args(path, argc, argv) != 0) {
    return kExitError;
  }
  if (fail != NULL && *fail != '\0') {
    if (fputs("MakeAppx : error: fake failure\n", stderr) < 0) {
      return kExitError;
    }
    return kExitMakeAppxFailed;
  }
  for (index = 1; index + 1 < argc; index++) {
    if (!strcmp(argv[index], "/f")) {
      map = argv[index + 1];
    } else if (!strcmp(argv[index], "/p")) {
      out = argv[index + 1];
    }
  }
  if (!map || !out) {
    return kExitError;
  }
  join(path, sizeof path, capture, "mapping.txt");
  if (copy_file(map, path) != 0) {
    return kExitError;
  }
  if (snprintf(src, sizeof src, "%s", map) < 0) {
    return kExitError;
  }
  slash = strrchr(src, '/');
  if (!slash) {
    slash = strrchr(src, '\\');
  }
  if (slash != NULL) {
    *slash = '\0';
  } else {
    src[0] = '.';
    src[1] = '\0';
  }
  join(manifest, sizeof manifest, src, "AppxManifest.xml");
  join(path, sizeof path, capture, "AppxManifest.xml");
  if (copy_file(manifest, path) != 0) {
    return kExitError;
  }
  if (write_package(out) != 0) {
    return kExitError;
  }
  return 0;
}
