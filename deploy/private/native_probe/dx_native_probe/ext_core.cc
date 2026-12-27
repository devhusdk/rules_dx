#define PY_SSIZE_T_CLEAN
#include <Python.h>
#include <methodobject.h>
#include <modsupport.h>
#include <moduleobject.h>
#include <pyport.h>
#include <pytypedefs.h>
#include <unicodeobject.h>

#ifdef _WIN32
#include <pyconfig.h>
#endif

#include <array>
#include <cstddef>
#include <cstring>
#include <string_view>

#ifdef _MSC_VER
#include <exception>
#endif

static_assert(PY_MAJOR_VERSION == 3, "Python 3 is required");

namespace {

constexpr std::string_view kGreeting = "dx-native-probe native";
constexpr Py_ssize_t kNoModuleState = -1;

PyObject *Greet(PyObject *, PyObject *) {
  const volatile size_t size = kGreeting.size();
  std::array<char, kGreeting.size() + 1> buffer{};
#ifdef _MSC_VER
  try {
    if (size != 0) {
      throw std::exception();
    }
  } catch (const std::exception &) {
    std::memcpy(buffer.data(), kGreeting.data(), size);
  }
#else
  std::memcpy(buffer.data(), kGreeting.data(), size);
#endif
  return PyUnicode_FromString(buffer.data());
}

} // namespace

PyMODINIT_FUNC PyInit_ext_core() {
  static std::array<PyMethodDef, 2> methods = {
      {
          {"greet", Greet, METH_NOARGS, "Return the probe greeting."},
          {nullptr, nullptr, 0, nullptr},
      },
  };
  static PyModuleDef module = {
      PyModuleDef_HEAD_INIT,
      "ext_core",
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
