#include "textmodel.h"

#include <QLocale>

#include <algorithm>
#include <limits>

TextModel::TextModel(QObject *parent)
    : QAbstractListModel(parent)
{
}

void TextModel::setIndex(std::shared_ptr<LineIndex> index)
{
    beginResetModel();
    m_index = std::move(index);
    m_marks.clear();
    endResetModel();
    emit marksChanged();
}

int TextModel::rowCount(const QModelIndex &parent) const
{
    if (parent.isValid() || !m_index)
        return 0;
    // QAbstractItemModel counts rows in an int; anything beyond that is past
    // the point where a person could scroll to it anyway.
    return int(qMin<qint64>(m_index->lineCount(), std::numeric_limits<int>::max()));
}

QVariant TextModel::data(const QModelIndex &index, int role) const
{
    if (!index.isValid() || !m_index)
        return {};

    const qint64 line = index.row();
    switch (role) {
    case TextRole:
        return m_index->line(line);
    case NumberRole:
        return formatNumber(line + 1);
    case MarkedRole:
        return m_marks.contains(line);
    case LineRole:
        return line;
    default:
        return {};
    }
}

QHash<int, QByteArray> TextModel::roleNames() const
{
    return {
        {TextRole, "text"},
        {NumberRole, "number"},
        {MarkedRole, "marked"},
        {LineRole, "line"},
    };
}

QString TextModel::formatNumber(qint64 value)
{
    static const QLocale locale(QLocale::English, QLocale::UnitedStates);
    return locale.toString(value);
}

QVector<qint64> TextModel::sortedMarks() const
{
    QVector<qint64> lines;
    lines.reserve(m_marks.size());
    for (qint64 line : m_marks)
        lines.append(line);
    std::sort(lines.begin(), lines.end());
    return lines;
}

void TextModel::setMarked(qint64 line, bool marked)
{
    if (!m_index || !m_index->hasLine(line))
        return;
    if (marked == m_marks.contains(line))
        return;

    if (marked)
        m_marks.insert(line);
    else
        m_marks.remove(line);

    const QModelIndex changed = index(int(line));
    emit dataChanged(changed, changed, {MarkedRole});
    emit marksChanged();
}

void TextModel::addMarks(const QVector<qint64> &lines)
{
    if (!m_index)
        return;
    for (qint64 line : lines)
        if (m_index->hasLine(line))
            m_marks.insert(line);
    marksBulkChanged();
}

void TextModel::clearMarks()
{
    if (m_marks.isEmpty())
        return;
    m_marks.clear();
    marksBulkChanged();
}

void TextModel::marksBulkChanged()
{
    const int rows = rowCount();
    if (rows > 0)
        emit dataChanged(index(0), index(rows - 1), {MarkedRole});
    emit marksChanged();
}
