#include "qt/tests/gui_test.h"

#include <QApplication>
#include <QColor>
#include <QDeadlineTimer>
#include <QDialog>
#include <QFile>
#include <QFont>
#include <QFontDatabase>
#include <QFontInfo>
#include <QGuiApplication>
#include <QImage>
#include <QLabel>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickWindow>
#include <QSGRendererInterface>
#include <QSet>
#include <QStringList>
#include <QTest>

#include <algorithm>
#include <initializer_list>
#include <iostream>
#include <memory>

#ifdef __APPLE__
#include <mach-o/dyld.h>

#include <cstdint>
#elif defined(_WIN32)
#include <windows.h>
// The other Windows headers must follow windows.h.
#include <libloaderapi.h>
#include <minwindef.h>
#include <process.h>
#include <processthreadsapi.h>
#include <psapi.h>

#include <cstdio>

#include <vector>
#endif

#include "ui_dialog.h"

namespace {

constexpr int kDarkGray = 96;
constexpr int kMinInkPixels = 20;
constexpr int kWindowWidth = 40;
constexpr int kWindowHeight = 30;
constexpr int kRedX = 5;
constexpr int kBlueX = 35;
constexpr int kMidY = 15;

#ifdef _WIN32
const QStringList kHostPrefixes = {"C:/Qt/", "C:/msys64/", "C:/vcpkg/"};
#elif defined(__APPLE__)
const QStringList kHostPrefixes = {"/usr/local/", "/opt/",
                                   "/Library/Frameworks/"};
#else
const QStringList kHostPrefixes = {"/usr/", "/lib/", "/lib64/", "/opt/"};
#endif

const QStringList kHostRuntime = {
    "ld-linux-aarch64.so.1",
    "ld-linux-x86-64.so.2",
    "libc.so.6",
    "libdl.so.2",
    "libm.so.6",
    "libpthread.so.0",
    "libresolv.so.2",
    "librt.so.1",
    "libstdc++.so.6",
};

#ifdef _WIN32
QSet<QString> MappedObjects() {
  constexpr size_t kMaxModules = 1024;
  constexpr DWORD kMaxPathChars = 32768;
  QSet<QString> paths;
  std::vector<HMODULE> modules(kMaxModules);
  DWORD needed = 0;
  const BOOL listed = K32EnumProcessModules(
      GetCurrentProcess(), modules.data(),
      static_cast<DWORD>(modules.size() * sizeof(HMODULE)), &needed);
  if (listed == 0) {
    return paths;
  }
  modules.resize(std::min<size_t>(needed / sizeof(HMODULE), modules.size()));
  std::vector<wchar_t> buffer(kMaxPathChars);
  for (HMODULE handle : modules) {
    const DWORD length =
        GetModuleFileNameW(handle, buffer.data(), kMaxPathChars);
    if (length == 0 || length >= kMaxPathChars) {
      continue;
    }
    paths.insert(QString::fromWCharArray(buffer.data(), length)
                     .replace(QLatin1Char('\\'), QLatin1Char('/')));
  }
  return paths;
}

QString Soname(const QString &path) {
  return path.section(QLatin1Char('/'), -1);
}

QString PinnedFont() { return QStringLiteral("DejaVu Sans"); }
#elif defined(__APPLE__)
QStringList LoadedImages() {
  QStringList paths;
  for (uint32_t index = 0; index < _dyld_image_count(); ++index) {
    paths.append(QString::fromLocal8Bit(_dyld_get_image_name(index)));
  }
  return paths;
}

QSet<QString> MappedObjects() {
  const QStringList images = LoadedImages();
  return QSet<QString>(images.begin(), images.end());
}

QString Soname(const QString &path) {
  return path.section(QLatin1Char('/'), -1);
}

bool IsQtFramework(const QString &path) {
  return path.contains(QStringLiteral(".framework/Versions/A/Qt"));
}

QString PinnedFont() { return QFontInfo(QFont()).family(); }

QStringList DuplicateFrameworks() {
  QStringList frameworks;
  for (const QString &path : LoadedImages()) {
    if (IsQtFramework(path)) {
      frameworks.append(Soname(path));
    }
  }
  QStringList twice;
  for (const QString &name : frameworks) {
    const QString problem = name + QStringLiteral(" is loaded more than once");
    if (frameworks.count(name) > 1 && !twice.contains(problem)) {
      twice.append(problem);
    }
  }
  return twice;
}
#else
QSet<QString> MappedObjects() {
  QFile maps(QStringLiteral("/proc/self/maps"));
  if (!maps.open(QIODevice::ReadOnly)) {
    return {};
  }
  QSet<QString> paths;
  for (const QByteArray &line : maps.readAll().split('\n')) {
    const qsizetype slash = line.indexOf('/');
    if (slash < 0) {
      continue;
    }
    const QString path = QString::fromLocal8Bit(line.mid(slash));
    if (path.contains(QStringLiteral(".so"))) {
      paths.insert(path);
    }
  }
  return paths;
}

QString Soname(const QString &path) {
  constexpr qsizetype kSoPrefixLength = 4;
  const QString name = path.section(QLatin1Char('/'), -1);
  const qsizetype suffix = name.indexOf(QStringLiteral(".so"));
  const qsizetype version =
      name.indexOf(QLatin1Char('.'), suffix + kSoPrefixLength);
  return version < 0 ? name : name.left(version);
}

QString PinnedFont() { return QStringLiteral("DejaVu Sans"); }
#endif

QStringList HostLeaks(QSet<QString> &names) {
  QStringList leaks;
  for (const QString &path : MappedObjects()) {
    const QString name = Soname(path);
    names.insert(name);
    const bool host = std::any_of(
        kHostPrefixes.begin(), kHostPrefixes.end(),
        [&](const QString &prefix) { return path.startsWith(prefix); });
    if (host && !kHostRuntime.contains(name)) {
      leaks.append(path);
    }
  }
  return leaks;
}

QStringList MissingLibraries(const QSet<QString> &names,
                             std::initializer_list<const char *> wanted) {
  QStringList missing;
  for (const char *name : wanted) {
    if (!names.contains(QLatin1String(name))) {
      missing.append(QLatin1String(name) + QStringLiteral(" is not loaded"));
    }
  }
  return missing;
}

std::unique_ptr<QObject> CreateRedBlueWindow(QQmlEngine &engine) {
  QQmlComponent component(&engine);
  component.setData(
      "import QtQuick\n"
      "Window {\n"
      "    width: 40\n"
      "    height: 30\n"
      "    color: \"#ff0000\"\n"
      "    Rectangle { x: 20; width: 20; height: 30; color: \"#0000ff\" }\n"
      "}\n",
      QUrl());
  std::unique_ptr<QObject> root(component.create());
  if (root == nullptr) {
    qWarning().noquote() << component.errorString();
  }
  return root;
}

} // namespace

void GuiTest::runsOnTheOffscreenPlatform() {
  QCOMPARE(QGuiApplication::platformName(), QStringLiteral("offscreen"));
}

void GuiTest::seesOnlyThePinnedFonts() {
#ifdef _WIN32
  QCOMPARE(QFontDatabase::families(), QStringList{PinnedFont()});
#elif defined(__APPLE__)
  QVERIFY(!PinnedFont().isEmpty());
  QVERIFY2(QFontDatabase::families().contains(PinnedFont()),
           qPrintable(PinnedFont()));
#else
  const QStringList generic = {
      QStringLiteral("Monospace"),
      QStringLiteral("Sans Serif"),
      QStringLiteral("Serif"),
  };
  QCOMPARE(QFontDatabase::families(),
           QStringList{QStringLiteral("DejaVu Sans")} + generic);
  for (const QString &family : generic) {
    QCOMPARE(QFontInfo(QFont(family)).family(), QStringLiteral("DejaVu Sans"));
  }
#endif
}

void GuiTest::rendersTheForm() {
  QDialog dialog;
  Ui::Dialog form;
  form.setupUi(&dialog);
  QCOMPARE(form.label->text(), QStringLiteral("Hello"));
  QCOMPARE(QFontInfo(form.label->font()).family(), PinnedFont());
  dialog.adjustSize();
  const QImage image = form.label->grab().toImage();
  QVERIFY(!image.isNull());
  int ink = 0;
  for (int row = 0; row < image.height(); ++row) {
    for (int col = 0; col < image.width(); ++col) {
      ink += qGray(image.pixel(col, row)) < kDarkGray ? 1 : 0;
    }
  }
  QVERIFY2(ink > kMinInkPixels,
           qPrintable(QStringLiteral("%1 dark pixels").arg(ink)));
}

void GuiTest::rendersQuickInSoftware() {
  QQmlEngine engine;
  const std::unique_ptr<QObject> root = CreateRedBlueWindow(engine);
  QVERIFY(root != nullptr);
  auto *window = qobject_cast<QQuickWindow *>(root.get());
  QVERIFY(window != nullptr);
  window->show();
  QVERIFY(QTest::qWaitForWindowExposed(
      window, QDeadlineTimer(QDeadlineTimer::Forever)));
  QCOMPARE(window->rendererInterface()->graphicsApi(),
           QSGRendererInterface::Software);
  const QImage image = window->grabWindow();
  QCOMPARE(image.size(), QSize(kWindowWidth, kWindowHeight));
  QCOMPARE(QColor(image.pixel(kRedX, kMidY)),
           QColor(QStringLiteral("#ff0000")));
  QCOMPARE(QColor(image.pixel(kBlueX, kMidY)),
           QColor(QStringLiteral("#0000ff")));
}

void GuiTest::loadsOnlyPinnedLibraries() {
  QSet<QString> names;
  const QStringList leaks = HostLeaks(names);
  QVERIFY2(leaks.isEmpty(), qPrintable(leaks.join(QLatin1Char('\n'))));
#ifdef _WIN32
  if (qEnvironmentVariableIsSet("DX_QT_TRACE_MODULES")) {
    for (const QString &path : MappedObjects()) {
      std::cerr << "dx-module: " << path.toUtf8().constData() << "\n";
    }
  }
  const QStringList problems =
      MissingLibraries(names, {"Qt6Core.dll", "Qt6Qml.dll", "Qt6Quick.dll"});
#elif defined(__APPLE__)
  const QStringList problems =
      DuplicateFrameworks() +
      MissingLibraries(names, {"libqoffscreen.dylib", "QtWidgets", "QtQuick",
                               "QtGui", "QtCore"});
#else
  const QStringList problems = MissingLibraries(names, {
                                                           "libqoffscreen.so",
                                                           "libQt6Widgets.so.6",
                                                           "libQt6Quick.so.6",
                                                           "libfontconfig.so.1",
                                                           "libfreetype.so.6",
                                                           "libdbus-1.so.3",
                                                           "libGL.so.1",
                                                           "libxkbcommon.so.0",
                                                       });
#endif
  QVERIFY2(problems.isEmpty(), qPrintable(problems.join(QLatin1Char('\n'))));
}

void GuiTest::loadsOneQtCore() {
#ifdef _WIN32
  const QString core = QStringLiteral("Qt6Core.dll");
#elif defined(__APPLE__)
  const QString core = QStringLiteral("QtCore");
#else
  const QString core = QStringLiteral("libQt6Core.so.6");
#endif
  QStringList loaded;
  for (const QString &path : MappedObjects()) {
    if (Soname(path) == core) {
      loaded.append(path);
    }
  }
  std::cerr << "dx-qtcore: "
            << loaded.join(QLatin1Char(' ')).toUtf8().constData() << "\n";
  QVERIFY2(loaded.size() == 1, qPrintable(loaded.join(QLatin1Char('\n'))));
}

#ifdef _WIN32
namespace {
QtMessageHandler &PreviousHandler() {
  static QtMessageHandler handler = nullptr;
  return handler;
}

// qAbort ends in __fastfail, which Windows Error Reporting can hold forever.
void exitOnFatal(QtMsgType type, const QMessageLogContext &context,
                 const QString &message) {
  if (PreviousHandler() != nullptr) {
    PreviousHandler()(type, context, message);
  } else {
    std::cerr << qPrintable(message) << "\n";
  }
  if (type == QtFatalMsg) {
    (void)std::fflush(nullptr);
    _exit(1);
  }
}
} // namespace
#endif

int main(int argc, char **argv) {
#ifdef _WIN32
  PreviousHandler() = qInstallMessageHandler(exitOnFatal);
#endif
  const QApplication app(argc, argv);
  GuiTest test;
  return QTest::qExec(&test, argc, argv);
}
