#include <ruby.h>

#include <stdexcept>
#include <string>

namespace {

VALUE Compiler(VALUE /*self*/) {
  std::string version;
  try {
    throw std::runtime_error(__VERSION__);
  } catch (const std::exception& error) {
    version = error.what();
  }
  return rb_str_new(version.data(), static_cast<long>(version.size()));
}

}  // namespace

extern "C" {

RUBY_FUNC_EXPORTED void Init_native_probe() {
  VALUE module = rb_define_module("NativeProbe");
  rb_define_singleton_method(module, "compiler", Compiler, 0);
}

}  // extern "C"
