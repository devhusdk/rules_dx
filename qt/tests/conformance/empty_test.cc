#include "empty_test.h"

#include <QTest>

#include "greet.h"

void EmptyTest::initTestCase() { QVERIFY(!greet(QString()).isEmpty()); }

QTEST_APPLESS_MAIN(EmptyTest)
