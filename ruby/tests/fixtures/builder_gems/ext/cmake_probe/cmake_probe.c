#include <ruby.h>
#include <ruby/version.h>

RUBY_FUNC_EXPORTED void Init_cmake_probe(void);

static VALUE builder(VALUE self) {
  (void)self;
  return rb_utf8_str_new_cstr("cmake");
}

static VALUE headers(VALUE self) {
  (void)self;
  return rb_sprintf("%d.%d", RUBY_API_VERSION_MAJOR, RUBY_API_VERSION_MINOR);
}

RUBY_FUNC_EXPORTED void Init_cmake_probe(void) {
  VALUE module = rb_define_module("CmakeProbe");
  rb_define_singleton_method(module, "builder", builder, 0);
  rb_define_singleton_method(module, "headers", headers, 0);
}
