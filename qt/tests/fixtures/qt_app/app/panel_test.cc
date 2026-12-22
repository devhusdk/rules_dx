#include "qt/tests/fixtures/qt_app/app/panel_test.h"

#include <QDeadlineTimer>
#include <QImage>
#include <QLabel>
#include <QPushButton>
#include <QTest>
#include <QWidget>

#include "qt/tests/fixtures/qt_app/tally/counter.h"
#include "ui_panel.h"

namespace {
constexpr int kDarkGray = 96;
} // namespace

void PanelTest::bumpsTheCounter() {
  QWidget panel;
  Ui::Panel form;
  form.setupUi(&panel);
  Counter counter;
  counter.setStep(3);
  QObject::connect(form.bump, &QPushButton::clicked, &counter,
                   &Counter::increment);
  QObject::connect(&counter, &Counter::valueChanged, form.label,
                   [&] { form.label->setText(counter.label()); });
  QTest::mouseClick(form.bump, Qt::LeftButton);
  QTest::mouseClick(form.bump, Qt::LeftButton);
  QCOMPARE(form.label->text(), QStringLiteral("tally 6"));
}

void PanelTest::rendersTheLabel() {
  QWidget panel;
  Ui::Panel form;
  form.setupUi(&panel);
  panel.show();
  QVERIFY(QTest::qWaitForWindowExposed(
      &panel, QDeadlineTimer(QDeadlineTimer::Forever)));
  const QImage image = form.label->grab().toImage();
  int ink = 0;
  for (int row = 0; row < image.height(); ++row) {
    for (int col = 0; col < image.width(); ++col) {
      ink += qGray(image.pixel(col, row)) < kDarkGray ? 1 : 0;
    }
  }
  QVERIFY2(ink > 20, qPrintable(QStringLiteral("%1 dark pixels").arg(ink)));
}

QTEST_MAIN(PanelTest)
