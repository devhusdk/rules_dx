#include "python/tests/fixtures/native_ext/dxprebuilt.h"

#include <stddef.h>

static const long kAnswer = 42;

PyMODINIT_FUNC PyInit_dxprebuilt(void) {
  static PyModuleDef module = {
      PyModuleDef_HEAD_INIT,
      "dxprebuilt",
      NULL,
      -1,
      NULL,
      NULL,
      NULL,
      NULL,
      NULL,
  };
  PyObject *created = PyModule_Create(&module);
  if (created != NULL &&
      PyModule_AddIntConstant(created, "ANSWER", kAnswer) != 0) {
    Py_CLEAR(created);
  }
  return created;
}
