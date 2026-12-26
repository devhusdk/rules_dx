#pragma once

#include <QObject>

class TwiceTest : public QObject {
  Q_OBJECT

private slots:
  void repeatsText();
};
