#ifndef DX_QT_QT_TASKS_STORE_TASK_MODEL_H
#define DX_QT_QT_TASKS_STORE_TASK_MODEL_H

#include <QAbstractListModel>
#include <QHash>
#include <QString>
#include <QVector>
#include <QtQmlIntegration/qqmlintegration.h>

#include <cstdint>

struct Task {
  QString title;
  QString asset;
  bool done = false;
};

class TaskModel : public QAbstractListModel {
  Q_OBJECT
  QML_ELEMENT
  Q_PROPERTY(int count READ count NOTIFY countChanged)
  Q_PROPERTY(int remaining READ remaining NOTIFY remainingChanged)
  Q_PROPERTY(QString path READ path WRITE setPath NOTIFY pathChanged)

public:
  enum class Role : std::uint16_t { Title = Qt::UserRole + 1, Asset, Done };
  Q_ENUM(Role)

  static constexpr int key(Role role) { return static_cast<int>(role); }

  using QAbstractListModel::QAbstractListModel;

  [[nodiscard]] int rowCount(const QModelIndex &parent) const override;
  [[nodiscard]] QVariant data(const QModelIndex &index,
                              int role) const override;
  [[nodiscard]] QHash<int, QByteArray> roleNames() const override;

  [[nodiscard]] int count() const;
  [[nodiscard]] int remaining() const;
  [[nodiscard]] QString path() const;
  void setPath(const QString &path);

  Q_INVOKABLE void add(const QString &title, const QString &asset);
  Q_INVOKABLE bool toggle(int row);
  Q_INVOKABLE bool remove(int row);
  [[nodiscard]] Q_INVOKABLE QString title(int row) const;
  [[nodiscard]] Q_INVOKABLE QString asset(int row) const;
  [[nodiscard]] Q_INVOKABLE bool isDone(int row) const;
  Q_INVOKABLE bool load();
  Q_INVOKABLE bool save();

signals:
  void countChanged();
  void remainingChanged();
  void pathChanged();
  void failed(const QString &);

private:
  [[nodiscard]] bool valid(int row) const;
  void reset(const QVector<Task> &tasks);

  QVector<Task> tasks_;
  QString path_;
};

#endif
