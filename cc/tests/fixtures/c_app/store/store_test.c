#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "cc/tests/fixtures/c_app/store/store.h"

#ifdef __cplusplus
#error "store_test.c must compile as C"
#endif

enum { ERR_LEN = 64, PATH_LEN = 512, LARGE_ITEMS = 100 };

#define STOCK "cc/tests/fixtures/c_app/store/stock.json"

#define TEXT(value) #value
#define LINE_TEXT(value) TEXT(value)
#define CHECK(cond)                                                            \
  if (!(cond)) {                                                               \
    return fail(__FILE__ ":" LINE_TEXT(__LINE__) ": " #cond "\n");             \
  }

static int fail(const char *where) {
  return fputs(where, stderr) == EOF ? 2 : 1;
}

/* Writes a stock file larger than the reader's first buffer. */
static int write_large_stock(const char *path) {
  FILE *file = fopen(path, "wb");
  if (file == NULL) {
    return 0;
  }
  int written = fputs("{\"items\":[", file) != EOF;
  for (int item = 0; written && item < LARGE_ITEMS; item++) {
    const char digits[] = {
        (char)('0' + (item / 10)),
        (char)('0' + (item % 10)),
        '\0',
    };
    written = fputs(item > 0 ? ",{\"name\":\"item-" : "{\"name\":\"item-",
                    file) != EOF &&
              fputs(digits, file) != EOF &&
              fputs("\",\"qty\":1,\"price_cents\":2}", file) != EOF;
  }
  written = written && fputs("]}", file) != EOF;
  return fclose(file) == 0 && written;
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

static int check_load(void) {
  CHECK(__STDC_VERSION__ >= 201112L);
  CHECK(store_schema() == 2);

  store_t store;
  char err[ERR_LEN] = "";
  CHECK(store_load(STOCK, &store, err, sizeof(err)) == 0);
  CHECK(store.count == 3);
  CHECK(store_total_cents(&store) == (120 * 35) + (300 * 8));
  const store_item *bolt = store_find(&store, "bolt-m6");
  CHECK(bolt != NULL && bolt->qty == 120 && bolt->price_cents == 35);
  CHECK(store_find(&store, "rivet") == NULL);
  store_free(&store);
  CHECK(store.count == 0 && store.items == NULL);
  return 0;
}

static int check_errors(void) {
  store_t store;
  char err[ERR_LEN] = "";
  CHECK(store_load("cc/tests/fixtures/c_app/store/missing.json", &store, err,
                   sizeof(err)) != 0);
  CHECK(strcmp(err, "cannot read stock file") == 0);
  CHECK(store.count == 0);

  CHECK(store_load("cc/tests/fixtures/c_app/store/not_json.txt", &store, err,
                   sizeof(err)) != 0);
  CHECK(strcmp(err, "stock file is not valid JSON") == 0);

  CHECK(store_load("cc/tests/fixtures/c_app/store/VERSION", &store, err,
                   sizeof(err)) != 0);
  CHECK(strcmp(err, "stock file has no items array") == 0);

  const char *malformed[] = {
      "cc/tests/fixtures/c_app/store/malformed/wrong_type.json",
      "cc/tests/fixtures/c_app/store/malformed/fractional.json",
      "cc/tests/fixtures/c_app/store/malformed/negative.json",
      "cc/tests/fixtures/c_app/store/malformed/huge.json",
  };
  for (size_t i = 0; i < sizeof(malformed) / sizeof(malformed[0]); i++) {
    CHECK(store_load(malformed[i], &store, err, sizeof(err)) != 0);
    CHECK(strcmp(err, "stock item is malformed") == 0);
    CHECK(store.count == 0 && store.items == NULL);
  }
  return 0;
}

static int check_large(void) {
  store_t store;
  char err[ERR_LEN] = "";
  const char *tmp = getenv("TEST_TMPDIR");
  CHECK(tmp != NULL);
  char large[PATH_LEN];
  CHECK(concat(large, sizeof(large), tmp, "/large_stock.json"));
  CHECK(write_large_stock(large));
  CHECK(store_load(large, &store, err, sizeof(err)) == 0);
  CHECK(store.count == LARGE_ITEMS);
  CHECK(store_total_cents(&store) == 200);
  CHECK(store_find(&store, "item-99") != NULL);
  store_free(&store);
  return 0;
}

int main(void) {
  int failed = check_load();
  if (failed == 0) {
    failed = check_errors();
  }
  if (failed == 0) {
    failed = check_large();
  }
  return failed;
}
