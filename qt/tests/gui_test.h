#ifndef DX_QT_GUI_TEST_H
#define DX_QT_GUI_TEST_H

#include <QObject>

class GuiTest : public QObject {
  Q_OBJECT

private slots:
  void runsOnTheOffscreenPlatform();
  void seesOnlyThePinnedFonts();
  void rendersTheForm();
  void rendersQuickInSoftware();
  void loadsOnlyPinnedLibraries();
  void loadsOneQtCore();
};

#endif
