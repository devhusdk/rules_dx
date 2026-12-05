#include <QCoreApplication>
#include <QObject>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QString>
#include <QStringList>
#include <QUrl>
#include <QtGlobal>

#include <algorithm>
#include <cstdlib>
#include <cstring>
#include <exception>
#include <fstream>
#include <iostream>
#include <memory>
#include <set>
#include <sstream>
#include <string>
#include <vector>

#ifdef __APPLE__
#include <mach-o/dyld.h>
#elif defined(_WIN32)
#include <windows.h>
// psapi.h must follow windows.h.
#include <psapi.h>
#endif

namespace {

constexpr int kExpectedAnswer = 42;

constexpr const char *kPinnedVersion = DX_QT_PINNED_VERSION;

const std::vector<std::string> kHostGlibc = {
    "ld-linux-aarch64.so.1",
    "ld-linux-x86-64.so.2",
    "libc.so.6",
    "libdl.so.2",
    "libm.so.6",
    "libpthread.so.0",
    "libresolv.so.2",
    "librt.so.1",
};

#ifdef _WIN32
const std::vector<std::string> kHostPrefixes = {"C:/Qt/", "C:/msys64/",
                                                "C:/vcpkg/"};

const std::vector<std::string> kRequired = {
    "Qt6Core",
    "Qt6Qml",
    "qmlplugin.dll",
};
#elif defined(__APPLE__)
const std::vector<std::string> kHostPrefixes = {"/usr/local/", "/opt/",
                                                "/Library/Frameworks/"};

const std::vector<std::string> kRequired = {
    "QtCore", "QtNetwork", "QtQml", "QtQmlModels", "libqmlplugin.dylib",
};
#else
const std::vector<std::string> kHostPrefixes = {
    "/usr/",
    "/lib/",
    "/lib64/",
    "/opt/",
};

#ifdef __aarch64__
constexpr const char *kPcre = "libpcre2-8.so.0";
#else
constexpr const char *kPcre = "libpcre.so.1";
#endif

const std::vector<std::string> kRequired = {
    "libQt6Core.so.6",
    "libQt6Network.so.6",
    "libQt6Qml.so.6",
    "libQt6QmlModels.so.6",
    "libicuuc.so.73",
    "libglib-2.0.so.0",
    kPcre,
    "libqmlplugin.so",
};
#endif

constexpr const char *kComponent =
    "import QtQml\n"
    "import QtQml.Models\n"
    "QtObject {\n"
    "    property ListModel model: ListModel { ListElement { value: 7 } }\n"
    "    property int answer: model.get(0).value * 6\n"
    "}\n";

std::string Basename(const std::string &path) {
  const auto slash = path.rfind('/');
  return slash == std::string::npos ? path : path.substr(slash + 1);
}

bool StartsWith(const std::string &text, const std::string &prefix) {
  return text.compare(0, prefix.size(), prefix) == 0;
}

bool OnHost(const std::string &path) {
  return std::any_of(
      kHostPrefixes.begin(), kHostPrefixes.end(),
      [&](const std::string &prefix) { return StartsWith(path, prefix); });
}

bool IsHostGlibc(const std::string &name) {
  return std::find(kHostGlibc.begin(), kHostGlibc.end(), name) !=
         kHostGlibc.end();
}

#ifdef _WIN32
std::set<std::string> MappedObjects() {
  constexpr size_t kMaxModules = 1024;
  constexpr DWORD kMaxPathChars = 32768;
  std::set<std::string> objects;
  std::vector<HMODULE> modules(kMaxModules);
  DWORD needed = 0;
  if (!K32EnumProcessModules(
          GetCurrentProcess(), modules.data(),
          static_cast<DWORD>(modules.size() * sizeof(HMODULE)), &needed)) {
    return objects;
  }
  const size_t count =
      std::min<size_t>(needed / sizeof(HMODULE), modules.size());
  for (size_t index = 0; index < count; ++index) {
    wchar_t buffer[kMaxPathChars];
    const DWORD length =
        GetModuleFileNameW(modules[index], buffer, kMaxPathChars);
    if (length == 0 || length >= kMaxPathChars) {
      continue;
    }
    QString path = QString::fromWCharArray(buffer, length);
    path.replace(QLatin1Char('\\'), QLatin1Char('/'));
    objects.insert(path.toUtf8().toStdString());
  }
  return objects;
}
#elif defined(__APPLE__)
std::set<std::string> MappedObjects() {
  std::set<std::string> objects;
  for (uint32_t index = 0; index < _dyld_image_count(); ++index) {
    objects.insert(_dyld_get_image_name(index));
  }
  return objects;
}
#else
std::set<std::string> MappedObjects() {
  std::set<std::string> objects;
  std::ifstream maps("/proc/self/maps");
  std::string line;
  while (std::getline(maps, line)) {
    const auto slash = line.find('/');
    if (slash == std::string::npos) {
      continue;
    }
    const std::string path = line.substr(slash);
    if (path.find(".so") != std::string::npos) {
      objects.insert(path);
    }
  }
  return objects;
}
#endif

std::string ImportRoot() {
  const char *qmldir = std::getenv("DX_QT_QMLDIR");
  const char *root = std::getenv("TEST_SRCDIR");
  if (qmldir == nullptr || root == nullptr) {
    return "";
  }
  std::string path = std::string(root) + "/" + qmldir;
  for (int level = 0; level < 2; ++level) {
    path = path.substr(0, path.rfind('/'));
  }
  return path;
}

int Fail(const std::string &message) {
  std::cerr << "qt probe: " << message << "\n";
  return 1;
}

int Run(int argc, char **argv) {
  if (std::strcmp(qVersion(), kPinnedVersion) != 0) {
    return Fail(std::string("loaded Qt ") + qVersion() + ", want " +
                kPinnedVersion);
  }
  const std::string imports = ImportRoot();
  if (imports.empty()) {
    return Fail(
        "DX_QT_QMLDIR and TEST_SRCDIR must name the pinned QML imports");
  }
  const QCoreApplication app(argc, argv);
  QQmlEngine engine;
  engine.setImportPathList(QStringList{QString::fromStdString(imports)});
  QQmlComponent component(&engine);
  component.setData(kComponent, QUrl(QStringLiteral("file:///probe.qml")));
  std::unique_ptr<QObject> object(component.create());
  if (!object) {
    return Fail("QML component failed: " +
                component.errorString().toStdString());
  }
  const int answer = object->property("answer").toInt();
  if (answer != kExpectedAnswer) {
    return Fail("QML evaluated answer " + std::to_string(answer) + ", want " +
                std::to_string(kExpectedAnswer));
  }
  const std::set<std::string> objects = MappedObjects();
  std::set<std::string> loaded;
  for (const auto &path : objects) {
    const std::string name = Basename(path);
    if (OnHost(path) && !IsHostGlibc(name)) {
      return Fail("loaded " + path + " from the host");
    }
    loaded.insert(name);
  }
  for (const auto &name : kRequired) {
    bool found = false;
    for (const auto &have : loaded) {
      found = found || StartsWith(have, name);
    }
    if (!found) {
      return Fail("expected " + name + " to be loaded");
    }
  }
  std::ostringstream report;
  for (const auto &path : objects) {
    report << path << "\n";
  }
  std::cout << "Qt " << qVersion() << " evaluated QML with " << objects.size()
            << " shared objects:\n"
            << report.str();
  return 0;
}

} // namespace

int main(int argc, char **argv) {
  try {
    return Run(argc, argv);
  } catch (const std::exception &error) {
    std::cerr << "qt probe: " << error.what() << "\n";
    return 1;
  }
}
