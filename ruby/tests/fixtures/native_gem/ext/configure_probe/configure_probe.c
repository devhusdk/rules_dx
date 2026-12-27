#include <ruby.h>

#include "bundled/bundled.h"
#include "configure_probe.h"

static VALUE Answer(VALUE self) {
  (void)self;
  return INT2NUM(bundled_answer() * PROBE_FLAG);
}

RUBY_FUNC_EXPORTED void Init_configure_probe(void) {
  rb_define_singleton_method(rb_define_module("ConfigureProbe"), "answer",
                             Answer, 0);
}
