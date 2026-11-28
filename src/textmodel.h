#pragma once

#include <QAbstractListModel>
#include <QSet>
#include <QVector>

#include <memory>

#include "lineindex.h"

// The visible lines. Qt asks only for the rows on screen, so the model can
// claim four hundred million rows without allocating anything per row.
class TextModel : public QAbstractListModel
{
    Q_OBJECT

public:
    enum Roles {
        TextRole = Qt::UserRole + 1,
        NumberRole,
        MarkedRole,
        LineRole,
    };

    explicit TextModel(QObject *parent = nullptr);

    void setIndex(std::shared_ptr<LineIndex> index);
    std::shared_ptr<LineIndex> lineIndex() const { return m_index; }

    int rowCount(const QModelIndex &parent = QModelIndex()) const override;
    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;

    int markCount() const { return int(m_marks.size()); }
    bool isMarked(qint64 line) const { return m_marks.contains(line); }
    QVector<qint64> sortedMarks() const;

    void setMarked(qint64 line, bool marked);
    void addMarks(const QVector<qint64> &lines);
    void clearMarks();

    // "1,000" — the grouping the user asked for, independent of the desktop
    // language, so the gutter always reads the same way.
    static QString formatNumber(qint64 value);

signals:
    void marksChanged();

private:
    void marksBulkChanged();

    std::shared_ptr<LineIndex> m_index;
    QSet<qint64> m_marks;
};
