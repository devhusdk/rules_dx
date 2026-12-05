#include "cc/tests/fixtures/c_app/cli/cli.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "cc/tests/fixtures/c_app/store/store.h"

enum {
  PATH_MAX_LEN = 4096,
  DIGITS_LEN = 24,
  DECIMAL_BASE = 10,
  MESSAGE_LEN = 64,
};

static int is_file(const char *path) {
  FILE *file = fopen(path, "rb");
  if (file == NULL) {
    return 0;
  }
  return fclose(file) == 0;
}

static int append(char *buf, size_t *used, const char *text) {
  size_t pos = *used;
  while (*text != '\0' && pos + 1 < PATH_MAX_LEN) {
    buf[pos++] = *text++;
  }
  buf[pos] = '\0';
  *used = pos;
  return *text == '\0';
}

static int join(char *buf, const char *dir, const char *rest) {
  size_t used = 0;
  return append(buf, &used, dir) && append(buf, &used, "/") &&
         append(buf, &used, rest);
}

static int from_manifest(char *buf, const char *manifest) {
  FILE *file = fopen(manifest, "r");
  if (file == NULL) {
    return 0;
  }
  const char *key = STOCK_RLOCATION;
  size_t len = strlen(key);
  char line[2 * PATH_MAX_LEN];
  int found = 0;
  while (!found && fgets(line, sizeof(line), file) != NULL) {
    if (strncmp(line, key, len) == 0 && len + 1 < sizeof(line) &&
        line[len] == ' ') {
      char *eol = strpbrk(line, "\r\n");
      if (eol != NULL) {
        *eol = '\0';
      }
      size_t used = 0;
      found = append(buf, &used, line + len + 1);
    }
  }
  return fclose(file) == 0 && found;
}

static const char *packaged_stock(const char *argv0, char *buf) {
  const char *dirs[] = {getenv("RUNFILES_DIR"), getenv("TEST_SRCDIR")};
  for (size_t k = 0; k < 2; k++) {
    if (dirs[k] != NULL && join(buf, dirs[k], STOCK_RLOCATION) &&
        is_file(buf)) {
      return buf;
    }
  }
  const char *manifest = getenv("RUNFILES_MANIFEST_FILE");
  if (manifest != NULL && from_manifest(buf, manifest)) {
    return buf;
  }
  char tree[PATH_MAX_LEN];
  size_t used = 0;
  if (append(tree, &used, argv0) && append(tree, &used, ".runfiles") &&
      join(buf, tree, STOCK_RLOCATION) && is_file(buf)) {
    return buf;
  }
  return STOCK_RLOCATION;
}

static const char *user_path(const char *path, char *buf) {
  const char *base = getenv("BUILD_WORKING_DIRECTORY");
  int absolute =
      path[0] == '/' || path[0] == '\\' || (path[0] != '\0' && path[1] == ':');
  if (base == NULL || absolute || !join(buf, base, path)) {
    return path;
  }
  return buf;
}

static int put(FILE *stream, const char *text) {
  return fputs(text, stream) != EOF;
}

static int put_number(FILE *stream, const char *prefix,
                      unsigned long long value) {
  char digits[DIGITS_LEN];
  size_t pos = sizeof(digits) - 1;
  digits[pos] = '\0';
  for (unsigned long long rest = value; pos == sizeof(digits) - 1 || rest != 0;
       rest /= DECIMAL_BASE) {
    digits[--pos] = (char)('0' + (rest % DECIMAL_BASE));
  }
  return put(stream, prefix) && put(stream, digits + pos);
}

static int put_item(FILE *out, const store_item *item) {
  return put(out, item->name) &&
         put_number(out, " ", (unsigned long long)item->qty) &&
         put_number(out, " @ ", (unsigned long long)item->price_cents) &&
         put(out, "\n");
}

static int flushed(FILE *stream) {
  return fflush(stream) == 0 && ferror(stream) == 0;
}

static int finish(FILE *out, FILE *err, int written, int code) {
  int out_ok = flushed(out);
  int err_ok = flushed(err);
  return written && out_ok && err_ok ? code : 1;
}

int cli_run(int argc, const char *const *argv, FILE *out, FILE *err) {
  char packaged[PATH_MAX_LEN];
  char resolved[PATH_MAX_LEN];
  const char *path = getenv("STOCK_FILE");
  int arg = 1;
  if (arg + 1 < argc && strcmp(argv[arg], "--file") == 0) {
    path = argv[arg + 1];
    arg += 2;
  }
  path = path != NULL ? user_path(path, resolved)
                      : packaged_stock(argv[0], packaged);
  const char *command = arg < argc ? argv[arg] : "list";

  store_t store;
  char message[MESSAGE_LEN] = "";
  if (store_load(path, &store, message, sizeof(message)) != 0) {
    return finish(out, err,
                  put(err, "stock: ") && put(err, message) && put(err, "\n"),
                  3);
  }
  int code = 0;
  int written = 1;
  if (strcmp(command, "list") == 0) {
    for (size_t k = 0; written && k < store.count; k++) {
      written = put_item(out, &store.items[k]);
    }
  } else if (strcmp(command, "total") == 0) {
    written = put_number(out, "total ",
                         (unsigned long long)store_total_cents(&store)) &&
              put(out, "\n");
  } else if (strcmp(command, "get") == 0 && arg + 1 < argc) {
    const store_item *item = store_find(&store, argv[arg + 1]);
    if (item == NULL) {
      written = put(err, "stock: no item ") && put(err, argv[arg + 1]) &&
                put(err, "\n");
      code = 4;
    } else {
      written = put(out, item->name) &&
                put_number(out, " ", (unsigned long long)item->qty) &&
                put(out, "\n");
    }
  } else {
    written =
        put(err, "usage: stock [--file FILE] (list | total | get NAME)\n");
    code = 2;
  }
  store_free(&store);
  return finish(out, err, written, code);
}
