#include <stdio.h>
#include <stdlib.h>
#include <string.h>

// Why: coverage under cl.exe also asks for LLVM coverage maps, but cl.exe
// links no LLVM profile runtime to name.
#ifdef __clang__

#define DX_STRING(text) #text
#define DX_SYMBOL(prefix, name) DX_STRING(prefix) name

enum { name_capacity = 4096 };

// Why: the LLVM profile runtime that each instrumented library links ships no
// header, so the call is bound to its C symbol by name.
void dx_set_profile_filename(const char *name) __asm__(
    DX_SYMBOL(__USER_LABEL_PREFIX__, "__llvm_profile_set_filename"));

static const char library_marker = 0;

// Why: two NIFs of one layout share a %m merge pool, so in one VM one NIF's
// counts replaced the other's. Each library carries its own profile runtime,
// and the address of library_marker differs between the libraries a process
// has loaded. The name is set from inside the library, so it holds on every OS
// and in every node, whatever the VM did with its environment.
__attribute__((constructor)) static void dx_nif_profile_name(void) {
  const char *pattern = getenv("LLVM_PROFILE_FILE");
  const char *pool = pattern == NULL ? NULL : strstr(pattern, "%m");
  if (pool == NULL) {
    return;
  }
  char name[name_capacity];
  const int length =
      snprintf(name, sizeof name, "%.*s%p-%s", (int)(pool - pattern), pattern,
               (const void *)&library_marker, pool);
  if (length < 0 || length >= name_capacity) {
    return;
  }
  dx_set_profile_filename(name);
}

#endif
