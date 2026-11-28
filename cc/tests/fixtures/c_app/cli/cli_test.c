#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "cc/tests/fixtures/c_app/cli/cli.h"

#define TEXT(value) #value
#define LINE_TEXT(value) TEXT(value)
#define CHECK(cond)                                                            \
  if (!(cond)) {                                                               \
    return fail(__FILE__ ":" LINE_TEXT(__LINE__) ": " #cond "\n");             \
  }

static int fail(const char *where) {
  return fputs(where, stderr) == EOF ? 2 : 1;
}

static int read_back(FILE *file, char *buf, size_t len) {
  buf[0] = '\0';
  if (fseek(file, 0, SEEK_SET) != 0) {
    return 0;
  }
  size_t got = fread(buf, 1, len - 1, file);
  buf[got] = '\0';
  return ferror(file) == 0;
}

static int run(char **argv, int argc, char *out, size_t out_len, char *err,
               size_t err_len) {
  FILE *out_file = tmpfile();
  FILE *err_file = tmpfile();
  if (out_file == NULL || err_file == NULL) {
    return -1;
  }
  int code = cli_run(argc, argv, out_file, err_file);
  int captured =
      read_back(out_file, out, out_len) && read_back(err_file, err, err_len);
  int closed = fclose(out_file) == 0;
  closed = fclose(err_file) == 0 && closed;
  return captured && closed ? code : -1;
}

static int run_unwritable(char **argv, int argc) {
  FILE *sink = fopen("cc/tests/fixtures/c_app/store/stock.json", "rb");
  if (sink == NULL) {
    return -1;
  }
  int code = cli_run(argc, argv, sink, sink);
  return fclose(sink) == 0 ? code : -1;
}

static int run_full(char **argv, int argc) {
  FILE *sink = fopen("/dev/full", "w");
  if (sink == NULL) {
    return 1;
  }
  int code = cli_run(argc, argv, sink, sink);
  return fclose(sink) == 0 || code == 1 ? code : -1;
}

static int append(char *buf, size_t cap, size_t *used, const char *text) {
  size_t pos = *used;
  while (*text != '\0' && pos + 1 < cap) {
    buf[pos++] = *text++;
  }
  buf[pos] = '\0';
  *used = pos;
  return *text == '\0';
}

static int concat(char *buf, size_t cap, const char *head, const char *tail) {
  size_t used = 0;
  return append(buf, cap, &used, head) && append(buf, cap, &used, tail);
}

static void set_env(const char *name, const char *value) {
#ifdef _WIN32
  _putenv_s(name, value != NULL ? value : "");
#else
  if (value != NULL) {
    setenv(name, value, 1);
  } else {
    unsetenv(name);
  }
#endif
}

static int write_file(const char *path, const char *text) {
  FILE *file = fopen(path, "wb");
  if (file == NULL) {
    return 0;
  }
  int written = fputs(text, file) != EOF;
  return fclose(file) == 0 && written;
}

static int lists_stock(char **argv, int argc) {
  char out[512];
  char err[512];
  return run(argv, argc, out, sizeof(out), err, sizeof(err)) == 0 &&
         strstr(out, "bolt-m6 120 @ 35") != NULL;
}

static int lacks_stock(char **argv, int argc) {
  char out[512];
  char err[512];
  return run(argv, argc, out, sizeof(out), err, sizeof(err)) == 3;
}

static int check_commands(void) {
  char out[512];
  char err[512];

  char *list[] = {"stock", "list"};
  CHECK(run(list, 2, out, sizeof(out), err, sizeof(err)) == 0);
  CHECK(strcmp(out, "bolt-m6 120 @ 35\nwasher-m6 300 @ 8\nnut-m6 0 @ 22\n") ==
        0);

  char *total[] = {"stock", "total"};
  CHECK(run(total, 2, out, sizeof(out), err, sizeof(err)) == 0);
  CHECK(strcmp(out, "total 6600\n") == 0);

  char *get[] = {"stock", "get", "washer-m6"};
  CHECK(run(get, 3, out, sizeof(out), err, sizeof(err)) == 0);
  CHECK(strcmp(out, "washer-m6 300\n") == 0);
  return 0;
}

static int check_failures(void) {
  char out[512];
  char err[512];

  char *missing[] = {"stock", "get", "rivet"};
  CHECK(run(missing, 3, out, sizeof(out), err, sizeof(err)) == 4);
  CHECK(strcmp(err, "stock: no item rivet\n") == 0 && out[0] == '\0');

  char *bad_cmd[] = {"stock", "sell"};
  CHECK(run(bad_cmd, 2, out, sizeof(out), err, sizeof(err)) == 2);
  CHECK(strstr(err, "usage:") == err);

  char *no_file[] = {"stock", "--file",
                     "cc/tests/fixtures/c_app/store/absent.json", "list"};
  CHECK(run(no_file, 4, out, sizeof(out), err, sizeof(err)) == 3);
  CHECK(strcmp(err, "stock: cannot read stock file\n") == 0);

  char *bad_file[] = {"stock", "--file",
                      "cc/tests/fixtures/c_app/store/malformed/negative.json",
                      "list"};
  CHECK(run(bad_file, 4, out, sizeof(out), err, sizeof(err)) == 3);
  CHECK(strcmp(err, "stock: stock item is malformed\n") == 0);
  return 0;
}

static int check_unwritable(void) {
  char *list[] = {"stock", "list"};
  CHECK(run_unwritable(list, 2) == 1);
  char *total[] = {"stock", "total"};
  CHECK(run_unwritable(total, 2) == 1);
  char *get[] = {"stock", "get", "washer-m6"};
  CHECK(run_unwritable(get, 3) == 1);
  char *missing[] = {"stock", "get", "rivet"};
  CHECK(run_unwritable(missing, 3) == 1);
  char *bad_cmd[] = {"stock", "sell"};
  CHECK(run_unwritable(bad_cmd, 2) == 1);
  char *no_file[] = {"stock", "--file",
                     "cc/tests/fixtures/c_app/store/absent.json", "list"};
  CHECK(run_unwritable(no_file, 4) == 1);
  CHECK(run_full(list, 2) == 1);
  CHECK(run_full(missing, 3) == 1);
  return 0;
}

static int check_tree_and_working_dir(const char *root) {
  size_t root_len = strlen(root);
  if (root_len > 9 && strcmp(root + root_len - 9, ".runfiles") == 0) {
    char binary[4096];
    CHECK(concat(binary, sizeof(binary), root, ""));
    binary[root_len - 9] = '\0';
    char *tree[] = {binary, "list"};
    CHECK(lists_stock(tree, 2));
  }

  char *plain[] = {"stock", "list"};
  set_env("BUILD_WORKING_DIRECTORY", root);
  set_env("STOCK_FILE", STOCK_RLOCATION);
  CHECK(lists_stock(plain, 2));
  return 0;
}

static int check_runfiles_fallbacks(void) {
  char root[4096];
  char tmp[4096];
  const char *found = getenv("RUNFILES_DIR");
  if (found == NULL) {
    found = getenv("TEST_SRCDIR");
  }
  CHECK(found != NULL && concat(root, sizeof(root), found, ""));
  const char *tmp_env = getenv("TEST_TMPDIR");
  CHECK(tmp_env != NULL && concat(tmp, sizeof(tmp), tmp_env, ""));

  char stock[4096];
  char manifest[4096];
  char absent[4096];
  char listing[8192];
  CHECK(concat(stock, sizeof(stock), root, "/" STOCK_RLOCATION));
  CHECK(concat(manifest, sizeof(manifest), tmp, "/stock.manifest"));
  CHECK(concat(absent, sizeof(absent), tmp, "/absent.manifest"));
  set_env("STOCK_FILE", NULL);
  set_env("RUNFILES_DIR", "/nonexistent");
  set_env("TEST_SRCDIR", "/nonexistent");

  char *plain[] = {"stock", "list"};
  size_t used = 0;
  CHECK(append(listing, sizeof(listing), &used,
               "other /nowhere\r\n" STOCK_RLOCATION
               ".bak /nowhere\n" STOCK_RLOCATION " ") &&
        append(listing, sizeof(listing), &used, stock) &&
        append(listing, sizeof(listing), &used, "\r\n"));
  CHECK(write_file(manifest, listing));
  set_env("RUNFILES_MANIFEST_FILE", manifest);
  CHECK(lists_stock(plain, 2));

  CHECK(write_file(manifest, "other /nowhere\n"));
  CHECK(lacks_stock(plain, 2));
  set_env("RUNFILES_MANIFEST_FILE", absent);
  CHECK(lacks_stock(plain, 2));

  set_env("RUNFILES_MANIFEST_FILE", NULL);
  return check_tree_and_working_dir(root);
}

int main(void) {
  int failed = check_commands();
  if (failed == 0) {
    failed = check_failures();
  }
  if (failed == 0) {
    failed = check_unwritable();
  }
  if (failed == 0) {
    failed = check_runfiles_fallbacks();
  }
  return failed;
}
