#ifndef DX_QT_QT_APP_APP_PANEL_TEST_H
#define DX_QT_QT_APP_APP_PANEL_TEST_H

#include <QObject>

class PanelTest : public QObject {
  Q_OBJECT

private slots:
  void bumpsTheCounter();
  void rendersTheLabel();
};

#endif
