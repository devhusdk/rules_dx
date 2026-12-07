#define PY_SSIZE_T_CLEAN
#include <Python.h>
#include <methodobject.h>
#include <modsupport.h>
#include <moduleobject.h>
#include <pyport.h>
#include <pytypedefs.h>
#include <unicodeobject.h>

#include <array>
#include <cstddef>
#include <cstring>
#include <string_view>

static_assert(PY_MAJOR_VERSION == 3, "Python 3 is required");

namespace {

constexpr std::string_view kGreeting = "dx-native-probe native";
constexpr Py_ssize_t kNoModuleState = -1;

PyObject *Greet(PyObject * /*self*/, PyObject * /*unused*/) {
  // A runtime-sized copy and a throw make MSVC import vcruntime140.dll.
  const volatile size_t size = kGreeting.size();
  std::array<char, kGreeting.size() + 1> buffer{};
  std::memcpy(buffer.data(), kGreeting.data(), size);
#ifdef _MSC_VER
  try {
    if (size != 0) {
      throw static_cast<int>(size);
    }
  } catch (int) {
  }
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
      PyModuleDef_HEAD_INIT, "ext_core",     nullptr,
      kNoModuleState,        methods.data(),
  };
  return PyModule_Create(&module);
}
