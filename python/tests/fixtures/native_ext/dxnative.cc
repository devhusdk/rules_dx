#define PY_SSIZE_T_CLEAN
#include <Python.h>

#include <array>
#include <cstddef>
#include <string>
#include <vector>

#ifdef _WIN32
#include <sdkddkver.h>
#endif

namespace {

PyObject *Join(PyObject * /*self*/, PyObject *args) {
  PyObject *list = nullptr;
  const char *sep = nullptr;
  Py_ssize_t sep_len = 0;
  if (PyArg_ParseTuple(args, "O!s#", &PyList_Type, &list, &sep, &sep_len) ==
      0) {
    return nullptr;
  }
  std::vector<std::string> parts;
  const Py_ssize_t size = PyList_GET_SIZE(list);
  for (Py_ssize_t i = 0; i < size; ++i) {
    Py_ssize_t len = 0;
    const char *text = PyUnicode_AsUTF8AndSize(PyList_GET_ITEM(list, i), &len);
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
  return Py_BuildValue("(iiss)", PY_MAJOR_VERSION, PY_MINOR_VERSION, compiler,
                       version.c_str());
}

} // namespace

PyMODINIT_FUNC PyInit_dxnative() {
  static std::array<PyMethodDef, 3> methods = {{
      {"join", Join, METH_VARARGS, "Join a list of str with a separator."},
      {"build_info", BuildInfo, METH_NOARGS,
       "Return (major, minor, compiler, version) of the build."},
      {nullptr, nullptr, 0, nullptr},
  }};
  static PyModuleDef module = {
      PyModuleDef_HEAD_INIT, "dxnative", nullptr, -1, methods.data(),
  };
  return PyModule_Create(&module);
}
