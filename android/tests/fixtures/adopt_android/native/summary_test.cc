#include <exception>
#include <iostream>
#include <string>

#include "summary.h"

namespace {

int expect(const char *what, const std::string &got, const std::string &want) {
  if (got != want) {
    std::cerr << what << ": got '" << got << "', want '" << want << "'\n";
    return 1;
  }
  return 0;
}

} // namespace

int main() {
  try {
    int failures = 0;
    failures += expect("hello", adopt::Summarize("hello world"),
                       "words=2 adler32=1a0b045d");
    failures +=
        expect("empty", adopt::Summarize(""), "words=0 adler32=00000001");
    return failures;
  } catch (const std::exception &error) {
    std::cerr << "unexpected exception: " << error.what() << '\n';
    return 1;
  }
}
