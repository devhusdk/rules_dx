#include <QCoreApplication>
#include <QFile>
#include <QQmlApplicationEngine>
#include <QString>
#include <QVariant>

#include <cstdio>
#include <exception>
#include <iostream>

namespace {

int run(int argc, char **argv) {
  const QCoreApplication app(argc, argv);
  QFile banner(QStringLiteral(":/tally/banner.txt"));
  if (!banner.open(QIODevice::ReadOnly)) {
    std::cerr << "tally: missing resource :/tally/banner.txt\n";
    return 2;
  }
  std::cout << banner.readAll().constData();
  QQmlApplicationEngine engine;
  engine.loadFromModule("Tally", "Main");
  if (engine.rootObjects().isEmpty()) {
    std::cerr << "tally: cannot load Tally/Main\n";
    return 1;
  }
  QObject *root = engine.rootObjects().first();
  const int bumps = argc > 1 ? QString::fromLocal8Bit(argv[1]).toInt() : 1;
  for (int index = 0; index < bumps; ++index) {
    QMetaObject::invokeMethod(root, "bump");
  }
  const QObject *badge = root->property("badge").value<QObject *>();
  std::cout << badge->property("text").toString().toLocal8Bit().constData()
            << "\n";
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
