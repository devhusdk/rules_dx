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
#include <limits>
#include <optional>

extern "C" int dx_probe_add(int lhs, int rhs);

static_assert(PY_MAJOR_VERSION == 3, "Python 3 is required");

namespace {

constexpr Py_ssize_t kNoModuleState = -1;
constexpr Py_ssize_t kAddArgs = 2;

std::optional<int> IntArg(PyObject *args, Py_ssize_t index) {
  const long long value = PyLong_AsLongLong(PyTuple_GetItem(args, index));
  if (PyErr_Occurred() != nullptr) {
    return std::nullopt;
  }
  if (value < std::numeric_limits<int>::min() ||
      value > std::numeric_limits<int>::max()) {
    PyErr_SetString(PyExc_OverflowError, "add() argument does not fit in int");
    return std::nullopt;
  }
  return static_cast<int>(value);
}

PyObject *Add(PyObject *, PyObject *args) {
  if (PyTuple_Size(args) != kAddArgs) {
    PyErr_SetString(PyExc_TypeError, "add() takes exactly 2 arguments");
    return nullptr;
  }
  const std::optional<int> left = IntArg(args, 0);
  if (!left.has_value()) {
    return nullptr;
  }
  const std::optional<int> right = IntArg(args, 1);
  if (!right.has_value()) {
    return nullptr;
  }
  return PyLong_FromLong(dx_probe_add(*left, *right));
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
      PyModuleDef_HEAD_INIT,
      "ext_linked",
      nullptr,
      kNoModuleState,
      methods.data(),
      nullptr,
      nullptr,
      nullptr,
      nullptr,
  };
  return PyModule_Create(&module);
}
