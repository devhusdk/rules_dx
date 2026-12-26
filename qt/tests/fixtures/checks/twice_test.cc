#include "twice_test.h"

#include <QTest>

#include "twice.h"

void TwiceTest::repeatsText() {
  QCOMPARE(twice(QStringLiteral("a")), QStringLiteral("aa"));
}

QTEST_APPLESS_MAIN(TwiceTest)
