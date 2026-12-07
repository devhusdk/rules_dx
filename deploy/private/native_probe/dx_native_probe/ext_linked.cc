#define PY_SSIZE_T_CLEAN
#include <Python.h>
#include <longobject.h>
#include <methodobject.h>
#include <modsupport.h>
#include <moduleobject.h>
#include <pyerrors.h>
#include <pyport.h>
#include <pytypedefs.h>
#include <tupleobject.h>

#include <array>

extern "C" int dx_probe_add(int lhs, int rhs);

static_assert(PY_MAJOR_VERSION == 3, "Python 3 is required");

namespace {

constexpr Py_ssize_t kNoModuleState = -1;

PyObject *Add(PyObject * /*self*/, PyObject *args) {
  PyObject *lhs = PyTuple_GetItem(args, 0);
  PyObject *rhs = PyTuple_GetItem(args, 1);
  if (lhs == nullptr || rhs == nullptr) {
    return nullptr;
  }
  const long left = PyLong_AsLong(lhs);
  const long right = PyLong_AsLong(rhs);
  if (PyErr_Occurred() != nullptr) {
    return nullptr;
  }
  return PyLong_FromLong(
      dx_probe_add(static_cast<int>(left), static_cast<int>(right)));
}

} // namespace

PyMODINIT_FUNC PyInit_ext_linked() {
  static std::array<PyMethodDef, 2> methods = {
      {
          {"add", Add, METH_VARARGS, "Add two ints in the shared library."},
          {nullptr, nullptr, 0, nullptr},
      },
  };
  static PyModuleDef module = {
      PyModuleDef_HEAD_INIT, "ext_linked",   nullptr,
      kNoModuleState,        methods.data(),
  };
  return PyModule_Create(&module);
}
