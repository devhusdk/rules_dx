#include <stdarg.h>
#include <stdio.h>

static const struct {
  int (*print)(const char *, ...);
  int (*file_print)(FILE *, const char *, ...);
  int (*file_vprint)(FILE *, const char *, va_list);
  int (*buffer_vprint)(char *, size_t, const char *, va_list);
  int (*scan)(const char *, const char *, ...);
} dx_d_runtime_stdio __attribute__((used)) = {
    printf, fprintf, vfprintf, vsnprintf, sscanf,
};
