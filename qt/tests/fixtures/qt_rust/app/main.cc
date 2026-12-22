#include <QCoreApplication>
#include <QMetaObject>
#include <QObject>
#include <QQmlApplicationEngine>
#include <QString>
#include <QStringList>
#include <QVariant>

#include <cstdio>
#include <exception>
#include <iostream>

namespace {

constexpr int kUsage = 2;
constexpr int kRejected = 3;

int usage() {
  std::cerr << "usage: ledger <amount>...\n";
  return kUsage;
}

void print(const QString &text) {
  std::cout << text.toUtf8().constData() << "\n";
}

int run(int argc, char **argv) {
  const QCoreApplication app(argc, argv);
  const QStringList args = QCoreApplication::arguments().mid(1);
  if (args.isEmpty()) {
    return usage();
  }
  QList<int> amounts;
  for (const QString &arg : args) {
    bool numeric = false;
    amounts.append(arg.toInt(&numeric));
    if (!numeric) {
      std::cerr << "ledger: not an amount: " << arg.toUtf8().constData()
                << "\n";
      return kUsage;
    }
  }
  QQmlApplicationEngine engine;
  engine.loadFromModule("Ledger.Ui", "Main");
  if (engine.rootObjects().isEmpty()) {
    std::cerr << "ledger: cannot load Ledger.Ui/Main\n";
    return 1;
  }
  QObject *root = engine.rootObjects().first();
  for (const int amount : amounts) {
    bool added = false;
    QMetaObject::invokeMethod(root, "deposit", Q_RETURN_ARG(bool, added),
                              Q_ARG(int, amount));
    print(QStringLiteral("%1 %2")
              .arg(added ? QStringLiteral("added") : QStringLiteral("rejected"))
              .arg(amount));
  }
  QString summary;
  QMetaObject::invokeMethod(root, "summary", Q_RETURN_ARG(QString, summary));
  print(summary);
  const QVariantList rejections = root->property("rejections").toList();
  if (!rejections.isEmpty()) {
    QStringList seen;
    for (const QVariant &amount : rejections) {
      seen.append(amount.toString());
    }
    std::cerr << "ledger: rejected signal for "
              << seen.join(QStringLiteral(", ")).toUtf8().constData() << "\n";
    return kRejected;
  }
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
