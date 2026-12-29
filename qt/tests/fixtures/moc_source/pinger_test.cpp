#include <QObject>
#include <QTest>

#include "qt/tests/fixtures/moc_source/pinger_api.h"

namespace {
class TestPinger : public QObject {
  Q_OBJECT

private slots:
  void emitsSignalsBehindMacros() { QCOMPARE(countPings(), 2); }
};
} // namespace

QTEST_GUILESS_MAIN(TestPinger)

#include "pinger_test.moc"
