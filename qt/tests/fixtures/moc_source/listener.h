#ifndef DX_QT_MOC_SOURCE_LISTENER_H
#define DX_QT_MOC_SOURCE_LISTENER_H

#include <QObject>

class Listener {
public:
  Listener() = default;
  Listener(const Listener &) = delete;
  Listener(Listener &&) = delete;
  Listener &operator=(const Listener &) = delete;
  Listener &operator=(Listener &&) = delete;
  virtual ~Listener() = default;
  [[nodiscard]] virtual int heard() const = 0;
};

Q_DECLARE_INTERFACE(Listener, "dx.tests.Listener")

#endif
