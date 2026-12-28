#include <QtCore/private/qhooks_p.h>
#include <QtTest/private/qabstracttestlogger_p.h>
#include <QtTest/private/qtestlog_p.h>
#include <QtTest/private/qtestresult_p.h>
#ifdef QT_QUICKTEST_LIB
#include <QtQuickTest/private/qtestoptions_p.h>
#endif

#include <QObject>
#include <QString>
#include <atomic>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <iostream>
#include <memory>
#include <string>
#include <string_view>
#include <thread>

namespace {

static_assert(sizeof(QHooks::AddQObjectCallback) == sizeof(quintptr));

struct State {
  std::atomic<bool> logging = false;
  std::atomic<bool> has_tests = false;
  bool suite_started = false;
  bool finish_registered = false;
  bool finished = false;
  std::string premature_exit_file;
  std::thread::id main_thread = std::this_thread::get_id();
  QHooks::AddQObjectCallback previous_hook = nullptr;
};

#ifdef QT_QUICKTEST_LIB
constexpr bool loggers_start_suite = true;

bool onlyListsFunctions() { return QTest::printAvailableFunctions; }

bool selectsFunctions() {
  return onlyListsFunctions() || !QTest::testFunctions.isEmpty();
}
#else
constexpr bool loggers_start_suite = false;

bool onlyListsFunctions() { return false; }

bool selectsFunctions() { return false; }
#endif

State &state() {
  static State state;
  return state;
}

void armPrematureExit() {
  if (!state().premature_exit_file.empty()) {
    std::ofstream{state().premature_exit_file};
  }
}

void disarmPrematureExit() {
  if (!state().premature_exit_file.empty()) {
    static_cast<void>(std::remove(state().premature_exit_file.c_str()));
  }
}

class CountingLogger : public QAbstractTestLogger {
public:
  CountingLogger() : QAbstractTestLogger(nullptr) { state().logging = true; }
  ~CountingLogger() override { state().logging = false; }
  Q_DISABLE_COPY_MOVE(CountingLogger)

  void startLogging() override {
    state().suite_started = true;
    armPrematureExit();
  }
  void stopLogging() override {
    state().suite_started = true;
    disarmPrematureExit();
  }

  void enterTestFunction(const char *function) override {
    state().suite_started = true;
    std::string_view name = function;
    if (const auto scope = name.rfind(':'); scope != std::string_view::npos) {
      name.remove_prefix(scope + 1);
    }
    if (name != "initTestCase" && name != "cleanupTestCase") {
      state().has_tests = true;
    }
  }

  void addIncident(IncidentTypes type, const char * /*description*/,
                   const char * /*file*/, int /*line*/) override {
    if (type != Pass) {
      state().has_tests = true;
    }
  }

  void leaveTestFunction() override {}
  void addBenchmarkResult(const QBenchmarkResult & /*result*/) override {}
  void addMessage(MessageTypes /*type*/, const QString & /*message*/,
                  const char * /*file*/, int /*line*/) override {}
};

void finish() {
  state().finished = true;
  if (onlyListsFunctions()) {
    disarmPrematureExit();
  }
  if (!state().suite_started || state().has_tests || selectsFunctions()) {
    return;
  }
  const char *target = std::getenv("TEST_TARGET");
  std::cout.flush();
  std::cerr << (target != nullptr ? target : "This target")
            << " contains no tests. Add one, or remove the target.\n"
            << std::flush;
  std::_Exit(1);
}

void joinLoggers() {
  if (state().finished || state().logging) {
    return;
  }
  const bool suite_running = QTestLog::hasLoggers();
  if (!state().finish_registered) {
    state().finish_registered = true;
    if (std::atexit(finish) != 0) {
      std::abort();
    }
  }
  if (suite_running) {
    if (loggers_start_suite) {
      state().suite_started = true;
    }
    if (QTestResult::currentTestFunction() != nullptr) {
      state().suite_started = true;
      state().has_tests = true;
    }
    QTestLog::addLogger(std::make_unique<CountingLogger>());
    armPrematureExit();
  }
}

void objectAdded(QObject *object) {
  if (std::this_thread::get_id() == state().main_thread) {
    joinLoggers();
  }
  if (const auto previous = state().previous_hook; previous != nullptr) {
    previous(object);
  }
}

struct Hook {
  Hook() {
    state().premature_exit_file =
        qEnvironmentVariable("TEST_PREMATURE_EXIT_FILE").toStdString();
    qunsetenv("TEST_PREMATURE_EXIT_FILE");
    const QHooks::AddQObjectCallback added = &objectAdded;
    std::memcpy(static_cast<void *>(&state().previous_hook),
                &qtHookData[QHooks::AddQObject], sizeof(quintptr));
    std::memcpy(&qtHookData[QHooks::AddQObject],
                static_cast<const void *>(&added), sizeof(quintptr));
  }
};

const Hook hook;

} // namespace
