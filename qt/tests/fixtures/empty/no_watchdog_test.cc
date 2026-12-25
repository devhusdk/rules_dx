#include <QStringList>
#include <QTest>

#include "suites.h"

int main() {
  ObjectTest test;
  return QTest::qExec(&test, {QStringLiteral("no_watchdog_test"),
                              QStringLiteral("-callgrindchild")});
}
