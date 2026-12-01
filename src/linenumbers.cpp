#include "linenumbers.h"

#include "bookmarks.h"

#include <QAbstractTextDocumentLayout>
#include <QFontMetricsF>
#include <QPainter>
#include <QTextBlock>
#include <QTextLayout>
#include <QTextDocument>

LineNumbers::LineNumbers(QQuickItem *parent)
    : QQuickPaintedItem(parent)
{
    setAntialiasing(true);
}

QTextDocument *LineNumbers::textDocument() const
{
    return m_quickDocument ? m_quickDocument->textDocument() : nullptr;
}

void LineNumbers::setDocument(QQuickTextDocument *document)
{
    if (m_quickDocument == document)
        return;
    if (m_connected)
        disconnect(m_connected, nullptr, this, nullptr);
    m_quickDocument = document;
    m_connected = textDocument();
    if (m_connected) {
        connect(m_connected, &QTextDocument::blockCountChanged, this, [this] {
            updateLineCount();
            update();
        });
        connect(m_connected, &QTextDocument::contentsChanged, this, [this] {
            updateCursor();
            updateSelection();
            update();
        });
        if (auto *layout = m_connected->documentLayout()) {
            connect(layout, &QAbstractTextDocumentLayout::documentSizeChanged, this, [this] { update(); });
            connect(layout, &QAbstractTextDocumentLayout::update, this, [this] { update(); });
        }
    }
    updateLineCount();
    updateCursor();
    updateSelection();
    update();
    emit documentChanged();
}

void LineNumbers::setContentY(qreal y)
{
    if (qFuzzyCompare(m_contentY, y))
        return;
    m_contentY = y;
    update();
    emit contentYChanged();
}

void LineNumbers::setTopPadding(qreal padding)
{
    if (qFuzzyCompare(m_topPadding, padding))
        return;
    m_topPadding = padding;
    update();
    emit topPaddingChanged();
}

void LineNumbers::setFont(const QFont &font)
{
    if (m_font == font)
        return;
    m_font = font;
    update();
    emit fontChanged();
}

void LineNumbers::setColor(const QColor &color)
{
    if (m_color == color)
        return;
    m_color = color;
    update();
    emit colorChanged();
}

void LineNumbers::setCurrentColor(const QColor &color)
{
    if (m_currentColor == color)
        return;
    m_currentColor = color;
    update();
    emit colorChanged();
}

void LineNumbers::setMarkerColor(const QColor &color)
{
    if (m_markerColor == color)
        return;
    m_markerColor = color;
    update();
    emit colorChanged();
}

void LineNumbers::setSelectionColor(const QColor &color)
{
    if (m_selectionColor == color)
        return;
    m_selectionColor = color;
    update();
    emit colorChanged();
}

void LineNumbers::setSelectionStart(int position)
{
    if (m_selectionStart == position)
        return;
    m_selectionStart = position;
    updateSelection();
}

void LineNumbers::setSelectionEnd(int position)
{
    if (m_selectionEnd == position)
        return;
    m_selectionEnd = position;
    updateSelection();
}

void LineNumbers::updateSelection()
{
    int first = -1, last = -1;
    QTextDocument *doc = textDocument();
    const int start = qMin(m_selectionStart, m_selectionEnd);
    const int end = qMax(m_selectionStart, m_selectionEnd);
    if (doc && end > start) {
        first = lineOfPosition(start);
        const QTextBlock endBlock = doc->findBlock(qBound(0, end, qMax(0, doc->characterCount() - 1)));
        last = endBlock.isValid() ? endBlock.blockNumber() : first;
        // A selection of whole lines ends at the start of the next line, which it does not touch.
        if (last > first && endBlock.isValid() && end == endBlock.position())
            --last;
    }
    if (first == m_selectedFirst && last == m_selectedLast)
        return;
    m_selectedFirst = first;
    m_selectedLast = last;
    update();
    emit selectionChanged();
}

int LineNumbers::lineAtY(qreal y) const
{
    QTextDocument *doc = textDocument();
    if (!doc || !doc->documentLayout())
        return -1;
    const qreal docY = y + m_contentY - m_topPadding;
    int low = 0, high = doc->blockCount() - 1;
    while (low <= high) {
        const int mid = (low + high) / 2;
        const QRectF rect = doc->documentLayout()->blockBoundingRect(doc->findBlockByNumber(mid));
        if (docY < rect.top())
            high = mid - 1;
        else if (docY >= rect.bottom())
            low = mid + 1;
        else
            return mid;
    }
    return -1;
}

void LineNumbers::setCursorPosition(int position)
{
    if (m_cursorPosition == position)
        return;
    m_cursorPosition = position;
    updateCursor();
}

void LineNumbers::updateCursor()
{
    QTextDocument *doc = textDocument();
    int line = 0, column = 0;
    if (doc) {
        const QTextBlock block = doc->findBlock(qBound(0, m_cursorPosition, qMax(0, doc->characterCount() - 1)));
        if (block.isValid()) {
            line = block.blockNumber();
            column = m_cursorPosition - block.position();
        }
    }
    if (line != m_currentLine || column != m_currentColumn) {
        const bool lineMoved = line != m_currentLine;
        m_currentLine = line;
        m_currentColumn = column;
        if (lineMoved)
            update();
        emit cursorChanged();
    }
}

void LineNumbers::updateLineCount()
{
    QTextDocument *doc = textDocument();
    const int count = doc ? doc->blockCount() : 1;
    if (count != m_lineCount) {
        m_lineCount = count;
        emit lineCountChanged();
    }
}

int LineNumbers::positionOfLine(int line) const
{
    QTextDocument *doc = textDocument();
    if (!doc)
        return 0;
    const QTextBlock block = doc->findBlockByNumber(qBound(0, line, doc->blockCount() - 1));
    return block.isValid() ? block.position() : 0;
}

int LineNumbers::lineOfPosition(int position) const
{
    QTextDocument *doc = textDocument();
    if (!doc)
        return 0;
    const QTextBlock block = doc->findBlock(qBound(0, position, qMax(0, doc->characterCount() - 1)));
    return block.isValid() ? block.blockNumber() : 0;
}

void LineNumbers::paint(QPainter *painter)
{
    QTextDocument *doc = textDocument();
    if (!doc)
        return;
    QAbstractTextDocumentLayout *layout = doc->documentLayout();
    if (!layout)
        return;

    const qreal top = m_contentY - m_topPadding;
    const qreal bottom = top + height();
    const int count = doc->blockCount();

    // Binary search for the first block that reaches into view.
    int low = 0, high = count - 1, first = 0;
    while (low <= high) {
        const int mid = (low + high) / 2;
        const QRectF rect = layout->blockBoundingRect(doc->findBlockByNumber(mid));
        if (rect.bottom() < top) {
            low = mid + 1;
        } else {
            first = mid;
            high = mid - 1;
        }
    }

    painter->setFont(m_font);
    const QFontMetricsF metrics(m_font);
    const qreal right = width() - 12;

    for (QTextBlock block = doc->findBlockByNumber(first); block.isValid(); block = block.next()) {
        const QRectF rect = layout->blockBoundingRect(block);
        if (rect.top() > bottom)
            break;
        const int number = block.blockNumber();
        // The first visual line of the block, so a wrapped paragraph is
        // numbered on its first line, not centred across all of them.
        qreal lineHeight = metrics.height();
        if (const QTextLayout *textLayout = block.layout(); textLayout && textLayout->lineCount() > 0)
            lineHeight = textLayout->lineAt(0).height();
        const QRectF target(0, rect.top() - top, right, lineHeight);
        const bool selected = m_selectedFirst >= 0 && number >= m_selectedFirst && number <= m_selectedLast;
        if (selected)
            painter->fillRect(QRectF(0, rect.top() - top, width(), rect.height()), m_selectionColor);
        // With a selection the selected numbers stand out; without one, the cursor's line does.
        const bool current = m_selectedFirst >= 0 ? selected : number == m_currentLine;
        painter->setPen(current ? m_currentColor : m_color);
        QFont font = m_font;
        font.setBold(current);
        painter->setFont(font);
        painter->drawText(target, Qt::AlignRight | Qt::AlignVCenter, QString::number(number + 1));
        if (Bookmarks::isMarked(block)) {
            // Readout's ribbon: a small flag with a notched tail, 10 wide.
            const qreal h = qMin<qreal>(12, lineHeight * 0.62);
            const qreal w = h * 0.84;
            const qreal x = 8, y = target.center().y() - h / 2;
            const QPointF flag[] = {{x, y}, {x + w, y}, {x + w, y + h}, {x + w / 2, y + h * 0.7}, {x, y + h}};
            painter->setPen(Qt::NoPen);
            painter->setBrush(m_markerColor);
            painter->setRenderHint(QPainter::Antialiasing, true);
            painter->drawPolygon(flag, 5);
        }
    }
}
