#define PY_SSIZE_T_CLEAN
#include <Python.h>
#include <listobject.h>
#include <longobject.h>
#include <methodobject.h>
#include <modsupport.h>
#include <moduleobject.h>
#include <object.h>
#include <pyerrors.h>
#include <pyport.h>
#include <pytypedefs.h>
#include <tupleobject.h>
#include <unicodeobject.h>

#ifdef _WIN32
#include <pyconfig.h>
#endif

#include <array>
#include <cstddef>
#include <string>
#include <vector>

#ifdef _WIN32
#include <sdkddkver.h>
#endif

namespace {

constexpr Py_ssize_t kBuildInfoFields = 4;
constexpr Py_ssize_t kJoinArgs = 2;

PyObject *Join(PyObject * /*self*/, PyObject *args) {
  if (PyTuple_Size(args) != kJoinArgs) {
    PyErr_SetString(PyExc_TypeError, "join() takes exactly 2 arguments");
    return nullptr;
  }
  PyObject *list = PyTuple_GetItem(args, 0);
  PyObject *sep_object = PyTuple_GetItem(args, 1);
  if (PyObject_TypeCheck(list, &PyList_Type) == 0) {
    PyErr_SetString(PyExc_TypeError, "join() argument 1 must be list");
    return nullptr;
  }
  Py_ssize_t sep_len = 0;
  const char *sep = PyUnicode_AsUTF8AndSize(sep_object, &sep_len);
  const Py_ssize_t size = PyList_Size(list);
  if (sep == nullptr || size < 0) {
    return nullptr;
  }
  std::vector<std::string> parts;
  for (Py_ssize_t i = 0; i < size; ++i) {
    Py_ssize_t len = 0;
    const char *text = PyUnicode_AsUTF8AndSize(PyList_GetItem(list, i), &len);
    if (text == nullptr) {
      return nullptr;
    }
    parts.emplace_back(text, len);
  }
  std::string out;
  for (auto part = parts.begin(); part != parts.end(); ++part) {
    if (part != parts.begin()) {
      out.append(sep, static_cast<size_t>(sep_len));
    }
    out += *part;
  }
  return PyUnicode_FromStringAndSize(out.data(),
                                     static_cast<Py_ssize_t>(out.size()));
}

PyObject *BuildInfo(PyObject * /*self*/, PyObject * /*unused*/) {
#if defined(_MSC_VER) && defined(__clang__)
  const char *compiler = "clang-cl";
#elif defined(_MSC_VER)
  const char *compiler = "msvc";
#elif defined(__clang__)
  const char *compiler = "clang";
#elif defined(__GNUC__)
  const char *compiler = "gcc";
#else
  const char *compiler = "unknown";
#endif
  std::string version;
#ifdef _MSC_FULL_VER
  version += "msc=" + std::to_string(_MSC_FULL_VER) + " ";
#endif
#ifdef __clang_version__
  version += "clang=" __clang_version__;
#elif defined(__VERSION__)
  version += "cc=" __VERSION__;
#endif
#ifdef _WIN32
  version += " ntddi=" + std::to_string(WDK_NTDDI_VERSION);
#endif
  PyObject *result = PyTuple_New(kBuildInfoFields);
  if (result == nullptr) {
    return nullptr;
  }
  const std::array<PyObject *, kBuildInfoFields> items = {
      PyLong_FromLong(PY_MAJOR_VERSION),
      PyLong_FromLong(PY_MINOR_VERSION),
      PyUnicode_FromString(compiler),
      PyUnicode_FromString(version.c_str()),
  };
  for (Py_ssize_t index = 0; index < kBuildInfoFields; ++index) {
    if (items.at(static_cast<std::size_t>(index)) == nullptr ||
        PyTuple_SetItem(result, index,
                        items.at(static_cast<std::size_t>(index))) != 0) {
      for (Py_ssize_t rest = index + 1; rest < kBuildInfoFields; ++rest) {
        Py_DecRef(items.at(static_cast<std::size_t>(rest)));
      }
      Py_DecRef(result);
      return nullptr;
    }
  }
  return result;
}

} // namespace

PyMODINIT_FUNC PyInit_dxnative() {
  static std::array<PyMethodDef, 3> methods = {
      {
          {"join", Join, METH_VARARGS, "Join a list of str with a separator."},
          {
              "build_info",
              BuildInfo,
              METH_NOARGS,
              "Return (major, minor, compiler, version) of the build.",
          },
          {nullptr, nullptr, 0, nullptr},
      },
  };
  static PyModuleDef module = {
      PyModuleDef_HEAD_INIT,
      "dxnative",
      nullptr,
      -1,
      methods.data(),
      nullptr,
      nullptr,
      nullptr,
      nullptr,
  };
  return PyModule_Create(&module);
}
