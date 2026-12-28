#include <QObject>
#include <QTest>

#include "qt/tests/fixtures/moc_source/relay.h"

namespace {
class TestRelay : public QObject {
  Q_OBJECT

private slots:
  void relaysEachSignal() { QCOMPARE(countRelayed(3), 3); }
};
} // namespace

QTEST_GUILESS_MAIN(TestRelay)

#include "tst_inline.moc"
