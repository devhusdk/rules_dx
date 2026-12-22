#include <QCoreApplication>
#include <QDeadlineTimer>
#include <QFile>
#include <QFileInfo>
#include <QGuiApplication>
#include <QImage>
#include <QObject>
#include <QQmlError>
#include <QQuickItem>
#include <QQuickView>
#include <QQuickWindow>
#include <QSGRendererInterface>
#include <QStringList>

#include <cstdio>
#include <exception>
#include <iostream>

#include "qt/tests/fixtures/qt_tasks/store/task_model.h"

namespace {

constexpr int kUsage = 2;
constexpr int kStorage = 3;
constexpr int kImage = 4;
constexpr int kPollMs = 50;

void error(const QString &text) {
  std::cerr << "board: " << qPrintable(text) << "\n";
}

void use_bundled_fonts() {
  if (qEnvironmentVariableIsSet("FONTCONFIG_FILE") ||
      qEnvironmentVariableIsSet("FONTCONFIG_PATH")) {
    return;
  }
  const QString exe = QFile::symLinkTarget(QStringLiteral("/proc/self/exe"));
  const QString conf = QFileInfo(exe).absolutePath() +
                       QStringLiteral("/resources/fonts/fonts.conf");
  if (QFileInfo::exists(conf)) {
    qputenv("FONTCONFIG_FILE", conf.toLocal8Bit());
  }
}

int run(int argc, char **argv) {
  use_bundled_fonts();
  if (qEnvironmentVariableIsEmpty("QT_QPA_PLATFORM")) {
    qputenv("QT_QPA_PLATFORM", "offscreen");
  }
  QQuickWindow::setGraphicsApi(QSGRendererInterface::Software);
  const QGuiApplication app(argc, argv);
  const QStringList args = QCoreApplication::arguments().mid(1);
  if (args.size() != 3 || args.at(0) != QStringLiteral("--store")) {
    std::cerr << "usage: board --store <path> <image>\n";
    return kUsage;
  }
  QQuickView view;
  view.setResizeMode(QQuickView::SizeViewToRootObject);
  view.loadFromModule("Tasks.Board", "Board");
  if (view.status() != QQuickView::Ready) {
    for (const QQmlError &failure : view.errors()) {
      error(failure.toString());
    }
    error(QStringLiteral("cannot load Tasks.Board/Board"));
    return 1;
  }
  auto *tasks = view.rootObject()->property("tasks").value<TaskModel *>();
  QObject::connect(tasks, &TaskModel::failed,
                   [](const QString &reason) { error(reason); });
  tasks->setPath(args.at(1));
  if (!tasks->load()) {
    return kStorage;
  }
  view.show();
  const QDeadlineTimer deadline(10000);
  while (!view.isExposed() && !deadline.hasExpired()) {
    QCoreApplication::processEvents(QEventLoop::AllEvents, kPollMs);
  }
  const QImage image = view.grabWindow();
  if (image.isNull() || !image.save(args.at(2))) {
    error(QStringLiteral("cannot write ") + args.at(2));
    return kImage;
  }
  std::cout << qPrintable(args.at(2)) << " " << image.width() << "x"
            << image.height() << " "
            << qPrintable(QGuiApplication::platformName()) << "\n";
  return 0;
}

} // namespace

int main(int argc, char **argv) {
  try {
    return run(argc, argv);
  } catch (const std::exception &failure) {
    (void)std::fputs(failure.what(), stderr);
    (void)std::fputc('\n', stderr);
    return 1;
  }
}
