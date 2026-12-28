#include <QtTest/QTest>

class tst_Simple : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void adds() { QCOMPARE(1 + 1, 2); }
};

QTEST_MAIN(tst_Simple)
#include "tst_simple.moc"
