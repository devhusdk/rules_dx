#include "suites.h"

#include <QTest>

void OneTest::passes() { QVERIFY(true); }

void ObjectTest::createsAnObject() {
  const QObject object;
  QVERIFY(object.children().isEmpty());
}

void SkippedSuite::initTestCase() { QSKIP("not here"); }

void SkippedSuite::fails() { QFAIL("the skipped suite ran"); }
