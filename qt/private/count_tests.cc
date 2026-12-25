#include <QtCore/private/qhooks_p.h>
#include <QtTest/private/qabstracttestlogger_p.h>
#include <QtTest/private/qtestlog_p.h>
#include <QtTest/private/qtestresult_p.h>

#include <QObject>
#include <QString>
#include <QStringList>
#include <atomic>
#include <cstdio>
#include <cstdlib>
#include <memory>
#include <string_view>
#include <thread>

QT_BEGIN_NAMESPACE
namespace QTest {
extern Q_TESTLIB_EXPORT bool printAvailableFunctions;
extern Q_TESTLIB_EXPORT QStringList testFunctions;
}
QT_END_NAMESPACE

namespace {

std::atomic<bool> logging = false;
bool suite_started = false;
std::atomic<bool> has_tests = false;

class CountingLogger : public QAbstractTestLogger {
 public:
  CountingLogger() : QAbstractTestLogger(nullptr) { logging = true; }
  ~CountingLogger() override { logging = false; }

  void enterTestFunction(const char *function) override {
    std::string_view name = function;
    if (const auto scope = name.rfind(':'); scope != std::string_view::npos) {
      name.remove_prefix(scope + 1);
    }
    if (name != "initTestCase" && name != "cleanupTestCase") {
      has_tests = true;
    }
  }

  void addIncident(IncidentTypes type, const char * /*description*/,
                   const char * /*file*/, int /*line*/) override {
    if (type != Pass) {
      has_tests = true;
    }
  }

  void leaveTestFunction() override {}
  void addBenchmarkResult(const QBenchmarkResult & /*result*/) override {}
  void addMessage(MessageTypes /*type*/, const QString & /*message*/,
                  const char * /*file*/, int /*line*/) override {}
};

const std::thread::id main_thread = std::this_thread::get_id();
const quintptr previous_hook = qtHookData[QHooks::AddQObject];
bool finish_registered = false;
bool finished = false;

void finish() {
  finished = true;
  if (!suite_started || has_tests || QTest::printAvailableFunctions ||
      !QTest::testFunctions.isEmpty()) {
    return;
  }
  const char *target = std::getenv("TEST_TARGET");
  std::fflush(stdout);
  std::fprintf(stderr,
               "%s contains no tests. Add one, or remove the target.\n",
               target != nullptr ? target : "This target");
  std::fflush(stderr);
  std::_Exit(1);
}

void joinLoggers() {
  if (finished || logging) {
    return;
  }
  const bool suite_running = QTestLog::hasLoggers();
  if (!finish_registered) {
    finish_registered = true;
    std::atexit(finish);
  }
  if (suite_running) {
    suite_started = true;
    if (QTestResult::currentTestFunction() != nullptr) {
      has_tests = true;
    }
    QTestLog::addLogger(std::make_unique<CountingLogger>());
  }
}

void objectAdded(QObject *object) {
  if (std::this_thread::get_id() == main_thread) {
    joinLoggers();
  }
  if (previous_hook != 0) {
    reinterpret_cast<QHooks::AddQObjectCallback>(previous_hook)(object);
  }
}

struct Hook {
  Hook() {
    qtHookData[QHooks::AddQObject] = reinterpret_cast<quintptr>(&objectAdded);
  }
};

const Hook hook;

}  // namespace
