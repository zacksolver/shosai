#pragma once

#include <QColor>
#include <QFont>
#include <QPointer>
#include <QQuickPaintedItem>
#include <QQuickTextDocument>

class QTextDocument;

// The editor's gutter. It reads line positions from the editor's own text
// layout, so numbers stay aligned with wrapped lines, and paints only the
// lines in view: a 200,000-line file costs the same as a 20-line one.
class LineNumbers : public QQuickPaintedItem
{
    Q_OBJECT
    Q_PROPERTY(QQuickTextDocument *document READ document WRITE setDocument NOTIFY documentChanged)
    Q_PROPERTY(qreal contentY READ contentY WRITE setContentY NOTIFY contentYChanged)
    Q_PROPERTY(qreal topPadding READ topPadding WRITE setTopPadding NOTIFY topPaddingChanged)
    Q_PROPERTY(QFont font READ font WRITE setFont NOTIFY fontChanged)
    Q_PROPERTY(QColor color READ color WRITE setColor NOTIFY colorChanged)
    Q_PROPERTY(QColor currentColor READ currentColor WRITE setCurrentColor NOTIFY colorChanged)
    Q_PROPERTY(QColor markerColor READ markerColor WRITE setMarkerColor NOTIFY colorChanged)
    Q_PROPERTY(int cursorPosition READ cursorPosition WRITE setCursorPosition NOTIFY cursorChanged)
    Q_PROPERTY(int currentLine READ currentLine NOTIFY cursorChanged)
    Q_PROPERTY(int currentColumn READ currentColumn NOTIFY cursorChanged)
    Q_PROPERTY(int lineCount READ lineCount NOTIFY lineCountChanged)
    // The editor's selection: the numbers of the lines it covers are drawn on a band of selectionColor.
    Q_PROPERTY(int selectionStart READ selectionStart WRITE setSelectionStart NOTIFY selectionChanged)
    Q_PROPERTY(int selectionEnd READ selectionEnd WRITE setSelectionEnd NOTIFY selectionChanged)
    Q_PROPERTY(QColor selectionColor READ selectionColor WRITE setSelectionColor NOTIFY colorChanged)
    // 0-based first and last highlighted line; -1 when nothing is selected.
    Q_PROPERTY(int selectedFirstLine READ selectedFirstLine NOTIFY selectionChanged)
    Q_PROPERTY(int selectedLastLine READ selectedLastLine NOTIFY selectionChanged)

public:
    explicit LineNumbers(QQuickItem *parent = nullptr);

    QQuickTextDocument *document() const { return m_quickDocument; }
    void setDocument(QQuickTextDocument *document);
    qreal contentY() const { return m_contentY; }
    void setContentY(qreal y);
    qreal topPadding() const { return m_topPadding; }
    void setTopPadding(qreal padding);
    QFont font() const { return m_font; }
    void setFont(const QFont &font);
    QColor color() const { return m_color; }
    void setColor(const QColor &color);
    QColor currentColor() const { return m_currentColor; }
    void setCurrentColor(const QColor &color);
    int cursorPosition() const { return m_cursorPosition; }
    void setCursorPosition(int position);
    int currentLine() const { return m_currentLine; }
    int currentColumn() const { return m_currentColumn; }
    int lineCount() const { return m_lineCount; }
    QColor markerColor() const { return m_markerColor; }
    void setMarkerColor(const QColor &color);
    int selectionStart() const { return m_selectionStart; }
    void setSelectionStart(int position);
    int selectionEnd() const { return m_selectionEnd; }
    void setSelectionEnd(int position);
    QColor selectionColor() const { return m_selectionColor; }
    void setSelectionColor(const QColor &color);
    int selectedFirstLine() const { return m_selectedFirst; }
    int selectedLastLine() const { return m_selectedLast; }

    // The 0-based line drawn at y (gutter coordinates), for clicking a bookmark on or off.
    Q_INVOKABLE int lineAtY(qreal y) const;
    // Repaint after bookmarks change (they are not edits, so nothing else triggers it).
    Q_INVOKABLE void refresh() { update(); }

    // Start offset of a 0-based line, for "go to line" in the editor.
    Q_INVOKABLE int positionOfLine(int line) const;
    // The 0-based lines touched by a selection, for indenting and sorting.
    Q_INVOKABLE int lineOfPosition(int position) const;

    void paint(QPainter *painter) override;

signals:
    void documentChanged();
    void contentYChanged();
    void topPaddingChanged();
    void fontChanged();
    void colorChanged();
    void cursorChanged();
    void lineCountChanged();
    void selectionChanged();

private:
    void updateCursor();
    void updateLineCount();
    void updateSelection();
    QTextDocument *textDocument() const;

    QPointer<QQuickTextDocument> m_quickDocument;
    QPointer<QTextDocument> m_connected;
    qreal m_contentY = 0;
    qreal m_topPadding = 0;
    QFont m_font;
    QColor m_color = Qt::gray;
    QColor m_currentColor = Qt::white;
    QColor m_markerColor = Qt::yellow;
    int m_cursorPosition = 0;
    int m_currentLine = 0;
    int m_currentColumn = 0;
    int m_lineCount = 1;
    int m_selectionStart = 0;
    int m_selectionEnd = 0;
    QColor m_selectionColor = QColor(255, 255, 0, 80);
    int m_selectedFirst = -1;
    int m_selectedLast = -1;
};
