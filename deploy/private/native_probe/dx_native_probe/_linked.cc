#define PY_SSIZE_T_CLEAN
#include <Python.h>

#include <array>

extern "C" int dx_probe_add(int lhs, int rhs);

namespace {

PyObject *Add(PyObject * /*self*/, PyObject *args) {
  int lhs = 0;
  int rhs = 0;
  if (PyArg_ParseTuple(args, "ii", &lhs, &rhs) == 0) {
    return nullptr;
  }
  return PyLong_FromLong(dx_probe_add(lhs, rhs));
}

} // namespace

PyMODINIT_FUNC PyInit__linked() {
  static std::array<PyMethodDef, 2> methods = {{
      {"add", Add, METH_VARARGS, "Add two ints in the shared library."},
      {nullptr, nullptr, 0, nullptr},
  }};
  static PyModuleDef module = {
      PyModuleDef_HEAD_INIT, "_linked", nullptr, -1, methods.data(),
  };
  return PyModule_Create(&module);
}
