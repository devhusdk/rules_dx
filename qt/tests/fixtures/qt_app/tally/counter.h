#ifndef DX_QT_QT_APP_TALLY_COUNTER_H
#define DX_QT_QT_APP_TALLY_COUNTER_H

#include <QObject>
#include <QString>
#include <QtQmlIntegration/qqmlintegration.h>

class Counter : public QObject {
  Q_OBJECT
  QML_ELEMENT
  Q_PROPERTY(int value READ value WRITE setValue NOTIFY valueChanged)
  Q_PROPERTY(int step READ step WRITE setStep NOTIFY stepChanged)

public:
  explicit Counter(QObject *parent = nullptr);

  [[nodiscard]] int value() const;
  void setValue(int value);
  [[nodiscard]] int step() const;
  void setStep(int step);

  Q_INVOKABLE void increment();
  [[nodiscard]] Q_INVOKABLE QString label() const;

signals:
  void valueChanged();
  void stepChanged();

private:
  int value_ = 0;
  int step_ = 1;
};

#endif
