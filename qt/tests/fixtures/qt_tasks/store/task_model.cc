#include "qt/tests/fixtures/qt_tasks/store/task_model.h"

#include <QFile>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QSaveFile>

#include <algorithm>
#include <iterator>

int TaskModel::rowCount(const QModelIndex &parent) const {
  return parent.isValid() ? 0 : static_cast<int>(tasks_.size());
}

QVariant TaskModel::data(const QModelIndex &index, int role) const {
  if (!index.isValid() || !valid(index.row())) {
    return {};
  }
  const Task &task = tasks_.at(index.row());
  if (role == Qt::DisplayRole || role == key(Role::Title)) {
    return task.title;
  }
  if (role == key(Role::Asset)) {
    return task.asset;
  }
  if (role == key(Role::Done)) {
    return task.done;
  }
  return {};
}

QHash<int, QByteArray> TaskModel::roleNames() const {
  return {{key(Role::Title), "title"},
          {key(Role::Asset), "asset"},
          {key(Role::Done), "done"}};
}

int TaskModel::count() const { return static_cast<int>(tasks_.size()); }

int TaskModel::remaining() const {
  return static_cast<int>(
      std::count_if(tasks_.cbegin(), tasks_.cend(),
                    [](const Task &task) { return !task.done; }));
}

QString TaskModel::path() const { return path_; }

void TaskModel::setPath(const QString &path) {
  if (path_ == path) {
    return;
  }
  path_ = path;
  emit pathChanged();
}

void TaskModel::add(const QString &title, const QString &asset) {
  const int row = count();
  beginInsertRows(QModelIndex(), row, row);
  tasks_.append(Task{title, asset, false});
  endInsertRows();
  emit countChanged();
  emit remainingChanged();
}

bool TaskModel::toggle(int row) {
  if (!valid(row)) {
    return false;
  }
  Task &task = *std::next(tasks_.begin(), row);
  task.done = !task.done;
  const QModelIndex changed = index(row);
  emit dataChanged(changed, changed, {key(Role::Done)});
  emit remainingChanged();
  return true;
}

bool TaskModel::remove(int row) {
  if (!valid(row)) {
    return false;
  }
  const bool open = !tasks_.at(row).done;
  beginRemoveRows(QModelIndex(), row, row);
  tasks_.removeAt(row);
  endRemoveRows();
  emit countChanged();
  if (open) {
    emit remainingChanged();
  }
  return true;
}

QString TaskModel::title(int row) const {
  return valid(row) ? tasks_.at(row).title : QString();
}

QString TaskModel::asset(int row) const {
  return valid(row) ? tasks_.at(row).asset : QString();
}

bool TaskModel::isDone(int row) const {
  return valid(row) && tasks_.at(row).done;
}

bool TaskModel::load() {
  QFile file(path_);
  if (!file.exists()) {
    reset({});
    return true;
  }
  if (!file.open(QIODevice::ReadOnly)) {
    emit failed(path_ + QStringLiteral(": ") + file.errorString());
    return false;
  }
  QJsonParseError error;
  const QJsonDocument document =
      QJsonDocument::fromJson(file.readAll(), &error);
  if (error.error != QJsonParseError::NoError || !document.isArray()) {
    emit failed(path_ + QStringLiteral(": not a task list"));
    return false;
  }
  QVector<Task> tasks;
  for (const auto &value : document.array()) {
    const QJsonObject object = value.toObject();
    tasks.append(Task{object.value(QStringLiteral("title")).toString(),
                      object.value(QStringLiteral("asset")).toString(),
                      object.value(QStringLiteral("done")).toBool()});
  }
  reset(tasks);
  return true;
}

bool TaskModel::save() {
  QJsonArray array;
  for (const Task &task : tasks_) {
    QJsonObject object;
    object.insert(QStringLiteral("title"), task.title);
    object.insert(QStringLiteral("asset"), task.asset);
    object.insert(QStringLiteral("done"), task.done);
    array.append(object);
  }
  QSaveFile file(path_);
  if (!file.open(QIODevice::WriteOnly) ||
      file.write(QJsonDocument(array).toJson(QJsonDocument::Indented)) < 0 ||
      !file.commit()) {
    emit failed(path_ + QStringLiteral(": ") + file.errorString());
    return false;
  }
  return true;
}

bool TaskModel::valid(int row) const { return row >= 0 && row < count(); }

void TaskModel::reset(const QVector<Task> &tasks) {
  const int before = count();
  const int open = remaining();
  beginResetModel();
  tasks_ = tasks;
  endResetModel();
  if (before != count()) {
    emit countChanged();
  }
  if (open != remaining()) {
    emit remainingChanged();
  }
}
