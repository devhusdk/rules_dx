#include "suites.h"

#include <QTest>

void OneTest::passes() { QVERIFY(true); }

void SkippedSuite::initTestCase() { QSKIP("not here"); }

void SkippedSuite::fails() { QFAIL("the skipped suite ran"); }
