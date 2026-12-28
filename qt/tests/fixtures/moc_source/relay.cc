#include "qt/tests/fixtures/moc_source/relay.h"

#include <QObject>

#include "qt/tests/fixtures/moc_source/listener.h"

namespace {
class Sender : public QObject {
  Q_OBJECT

signals:
  void sent();
};

class Counter : public QObject, public Listener {
  Q_OBJECT
  Q_INTERFACES(Listener)

public:
  [[nodiscard]] int heard() const override { return heard_; }
  void hear() { ++heard_; }

private:
  int heard_ = 0;
};
} // namespace

int countRelayed(int times) {
  Sender sender;
  Counter counter;
  QObject::connect(&sender, &Sender::sent, &counter, &Counter::hear);
  for (int i = 0; i < times; ++i) {
    emit sender.sent();
  }
  const auto *listener = qobject_cast<Listener *>(&counter);
  return listener == nullptr ? -1 : listener->heard();
}

#include "relay.moc"
