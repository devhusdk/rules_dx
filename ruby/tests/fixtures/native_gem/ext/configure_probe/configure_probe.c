#include <ruby.h>

int bundled_answer(void);

static VALUE Answer(VALUE self) {
  (void)self;
  return INT2NUM(bundled_answer() * PROBE_FLAG);
}

void Init_configure_probe(void);

RUBY_FUNC_EXPORTED void Init_configure_probe(void) {
  rb_define_singleton_method(rb_define_module("ConfigureProbe"), "answer", Answer, 0);
}
