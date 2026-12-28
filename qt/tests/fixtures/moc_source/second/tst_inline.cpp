#include <QObject>
#include <QTest>

namespace {
class TestRows : public QObject {
  Q_OBJECT

private slots:
  void doubles_data() {
    QTest::addColumn<int>("value");
    QTest::addColumn<int>("doubled");
    QTest::newRow("zero") << 0 << 0;
    QTest::newRow("two") << 2 << 4;
  }

  void doubles() {
    QFETCH(const int, value);
    QFETCH(const int, doubled);
    QCOMPARE(value * 2, doubled);
  }
};
} // namespace

QTEST_GUILESS_MAIN(TestRows)

#include "tst_inline.moc"
