#include <ruby.h>

RUBY_FUNC_EXPORTED void Init_rake_probe(void);

static VALUE builder(VALUE self) {
  (void)self;
  return rb_utf8_str_new_cstr("rake");
}

RUBY_FUNC_EXPORTED void Init_rake_probe(void) {
  rb_define_singleton_method(rb_define_module("RakeProbe"), "builder", builder,
                             0);
}
