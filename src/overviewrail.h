#pragma once

#include <QColor>
#include <QFont>
#include <QPointer>
#include <QQuickPaintedItem>
#include <QTimer>
#include <QVariantList>
#include <QVector>

#include <QQuickTextDocument>
class QTextDocument;

// The "Readout" overview rail: the whole file as a measuring scale down the right edge, with
// line-number ticks, bookmarks, find matches, the selection and the visible viewport.
// Line 0 is at the top, the last line at the bottom. Works from a QTextDocument (edit mode) or
// from plain numbers (large-file view, `document` null).
class OverviewRail : public QQuickPaintedItem
{
    Q_OBJECT
    Q_PROPERTY(QQuickTextDocument *document READ document WRITE setDocument NOTIFY documentChanged)
    Q_PROPERTY(qint64 lineCount READ lineCount WRITE setLineCount NOTIFY lineCountChanged)
    Q_PROPERTY(QVariantList marks READ marks WRITE setMarks NOTIFY marksChanged)
    Q_PROPERTY(QList<int> matchPositions READ matchPositions WRITE setMatchPositions NOTIFY matchPositionsChanged)
    Q_PROPERTY(QVariantList matchLines READ matchLines WRITE setMatchLines NOTIFY matchLinesChanged)
    Q_PROPERTY(qreal firstVisibleLine READ firstVisibleLine WRITE setFirstVisibleLine NOTIFY firstVisibleLineChanged)
    Q_PROPERTY(qreal lastVisibleLine READ lastVisibleLine WRITE setLastVisibleLine NOTIFY lastVisibleLineChanged)
    Q_PROPERTY(int selectionFirstLine READ selectionFirstLine WRITE setSelectionFirstLine NOTIFY selectionFirstLineChanged)
    Q_PROPERTY(int selectionLastLine READ selectionLastLine WRITE setSelectionLastLine NOTIFY selectionLastLineChanged)
    Q_PROPERTY(QColor color READ color WRITE setColor NOTIFY colorChanged)
    Q_PROPERTY(QColor accentColor READ accentColor WRITE setAccentColor NOTIFY accentColorChanged)
    Q_PROPERTY(QColor matchColor READ matchColor WRITE setMatchColor NOTIFY matchColorChanged)
    Q_PROPERTY(QColor inkColor READ inkColor WRITE setInkColor NOTIFY inkColorChanged)
    Q_PROPERTY(QColor backgroundColor READ backgroundColor WRITE setBackgroundColor NOTIFY backgroundColorChanged)
    Q_PROPERTY(QColor lineColor READ lineColor WRITE setLineColor NOTIFY lineColorChanged)
    Q_PROPERTY(QFont font READ font WRITE setFont NOTIFY fontChanged)

public:
    explicit OverviewRail(QQuickItem *parent = nullptr);

    // Pure maths (GUI free). Lines are 0-based; the scale maps line 0 to `top` and the last line
    // to top + height.
    static qint64 tickStep(qint64 lineCount, qreal height, qreal minGapPx);
    static qreal lineToY(qreal line, qint64 lineCount, qreal top, qreal height);
    static qreal yToLine(qreal y, qint64 lineCount, qreal top, qreal height);
    static QString groupDigits(qint64 n);

    void paint(QPainter *painter) override;

    // Rebuilds the bookmark and match line caches (and the line count) straight from a document.
    void rebuildFrom(QTextDocument *doc);
    const QVector<qint64> &bookmarkLines() const { return m_bookmarks; }
    const QVector<qint64> &matchLineCache() const { return m_matches; }
    qint64 effectiveLineCount() const { return m_lines; }

    Q_INVOKABLE void refresh();
    // A bookmark changed: rebuild a moment later, off the key press.
    Q_INVOKABLE void scheduleRefresh() { m_timer.start(); }

    QQuickTextDocument *document() const { return m_quickDoc; }
    void setDocument(QQuickTextDocument *d);
    qint64 lineCount() const { return m_lineCountProp; }
    void setLineCount(qint64 n);
    QVariantList marks() const { return m_marksProp; }
    void setMarks(const QVariantList &l);
    QList<int> matchPositions() const { return m_positionsProp; }
    void setMatchPositions(const QList<int> &l);
    QVariantList matchLines() const { return m_matchLinesProp; }
    void setMatchLines(const QVariantList &l);
    qreal firstVisibleLine() const { return m_first; }
    void setFirstVisibleLine(qreal v);
    qreal lastVisibleLine() const { return m_last; }
    void setLastVisibleLine(qreal v);
    int selectionFirstLine() const { return m_selFirst; }
    void setSelectionFirstLine(int v);
    int selectionLastLine() const { return m_selLast; }
    void setSelectionLastLine(int v);
    QColor color() const { return m_color; }
    void setColor(const QColor &c);
    QColor accentColor() const { return m_accent; }
    void setAccentColor(const QColor &c);
    QColor matchColor() const { return m_match; }
    void setMatchColor(const QColor &c);
    QColor inkColor() const { return m_ink; }
    void setInkColor(const QColor &c);
    QColor backgroundColor() const { return m_bg; }
    void setBackgroundColor(const QColor &c);
    QColor lineColor() const { return m_line; }
    void setLineColor(const QColor &c);
    QFont font() const { return m_font; }
    void setFont(const QFont &f);

signals:
    void documentChanged();
    void lineCountChanged();
    void marksChanged();
    void matchPositionsChanged();
    void matchLinesChanged();
    void firstVisibleLineChanged();
    void lastVisibleLineChanged();
    void selectionFirstLineChanged();
    void selectionLastLineChanged();
    void colorChanged();
    void accentColorChanged();
    void matchColorChanged();
    void inkColorChanged();
    void backgroundColorChanged();
    void lineColorChanged();
    void fontChanged();
    void jumpRequested(qreal line);

protected:
    void mousePressEvent(QMouseEvent *event) override;
    void mouseMoveEvent(QMouseEvent *event) override;

private:
    void connectDocument();
    void rebuildMatches(QTextDocument *doc);
    void rebuildFromProps();
    void jumpTo(qreal y);

    QQuickTextDocument *m_quickDoc = nullptr;
    QPointer<QTextDocument> m_doc;
    QTimer m_timer;
    qint64 m_lineCountProp = 1;
    QVariantList m_marksProp, m_matchLinesProp;
    QList<int> m_positionsProp;
    qint64 m_lines = 1;
    QVector<qint64> m_bookmarks, m_matches;
    qreal m_first = 0, m_last = 0;
    int m_selFirst = -1, m_selLast = -1;
    QColor m_color{"#888888"}, m_accent{"#4a9eff"}, m_match{"#e0a030"}, m_ink{"#dddddd"},
        m_bg{"#1c1c1c"}, m_line{"#333333"};
    QFont m_font;
};
