#include "overviewrail.h"

#include "bookmarks.h"

#include <QFontMetrics>
#include <QMouseEvent>
#include <QPainter>
#include <QQuickTextDocument>
#include <QTextBlock>
#include <QTextDocument>
#include <algorithm>
#include <cmath>

namespace {
constexpr qreal kPad = 4;
constexpr qreal kMinLabelGap = 48;

QVector<qint64> toLines(const QVariantList &l)
{
    QVector<qint64> v;
    v.reserve(l.size());
    for (const QVariant &x : l)
        v.append(x.toLongLong());
    std::sort(v.begin(), v.end());
    v.erase(std::unique(v.begin(), v.end()), v.end());
    return v;
}
} // namespace

OverviewRail::OverviewRail(QQuickItem *parent) : QQuickPaintedItem(parent)
{
    setAcceptedMouseButtons(Qt::LeftButton);
    setWidth(80);
    m_font.setPixelSize(13);
    m_timer.setSingleShot(true);
    m_timer.setInterval(150);
    connect(&m_timer, &QTimer::timeout, this, [this] { rebuildFrom(m_doc); update(); });
}

qint64 OverviewRail::tickStep(qint64 lineCount, qreal height, qreal minGapPx)
{
    const qreal perLine = std::max<qreal>(1, height) / std::max<qint64>(1, lineCount - 1);
    qint64 mag = 1;
    for (int guard = 0; guard < 18; ++guard) {
        for (qint64 m : {1, 2, 5}) {
            const qint64 step = m * mag;
            if (step * perLine >= minGapPx)
                return step;
        }
        mag *= 10;
    }
    return mag;
}

qreal OverviewRail::lineToY(qreal line, qint64 lineCount, qreal top, qreal height)
{
    return top + line / std::max<qint64>(1, lineCount - 1) * height;
}

qreal OverviewRail::yToLine(qreal y, qint64 lineCount, qreal top, qreal height)
{
    const qreal last = std::max<qint64>(1, lineCount - 1);
    const qreal line = (y - top) / std::max<qreal>(1, height) * last;
    return std::clamp(line, qreal(0), qreal(std::max<qint64>(0, lineCount - 1)));
}

QString OverviewRail::groupDigits(qint64 n)
{
    QString s = QString::number(n);
    for (int i = int(s.size()) - 3; i > 0; i -= 3)
        s.insert(i, QLatin1Char(','));
    return s;
}

void OverviewRail::rebuildFrom(QTextDocument *doc)
{
    m_bookmarks.clear();
    if (!doc) {
        rebuildFromProps();
        return;
    }
    m_lines = std::max(1, doc->blockCount());
    for (QTextBlock b = doc->begin(); b.isValid(); b = b.next())
        if (Bookmarks::isMarked(b))
            m_bookmarks.append(b.blockNumber());
    rebuildMatches(doc);
}

// Match positions to lines, only when the matches change. They arrive sorted, so walk forward
// from the previous match's block and only jump (findBlock) when the next one is far away.
void OverviewRail::rebuildMatches(QTextDocument *doc)
{
    m_matches.clear();
    if (!doc || m_positionsProp.isEmpty())
        return;
    const int chars = doc->characterCount();
    m_matches.reserve(m_positionsProp.size());
    QTextBlock block = doc->begin();
    for (int pos : std::as_const(m_positionsProp)) {
        pos = std::clamp(pos, 0, std::max(0, chars - 1));
        if (!block.isValid() || pos < block.position() || pos > block.position() + block.length() * 4)
            block = doc->findBlock(pos);
        while (block.isValid() && pos >= block.position() + block.length())
            block = block.next();
        if (!block.isValid())
            break;
        const qint64 line = block.blockNumber();
        if (m_matches.isEmpty() || m_matches.last() != line)
            m_matches.append(line);
    }
    if (!std::is_sorted(m_matches.begin(), m_matches.end())) {
        std::sort(m_matches.begin(), m_matches.end());
        m_matches.erase(std::unique(m_matches.begin(), m_matches.end()), m_matches.end());
    }
}

void OverviewRail::rebuildFromProps()
{
    m_lines = std::max<qint64>(1, m_lineCountProp);
    m_bookmarks = toLines(m_marksProp);
    m_matches = toLines(m_matchLinesProp);
}

void OverviewRail::connectDocument()
{
    if (m_doc)
        disconnect(m_doc, nullptr, this, nullptr);
    m_doc = m_quickDoc ? m_quickDoc->textDocument() : nullptr;
    if (m_doc)
        connect(m_doc, &QTextDocument::contentsChanged, this, [this] {
            // The scale follows the line count at once; bookmarks are re-read a moment later.
            const qint64 lines = std::max(1, m_doc->blockCount());
            if (lines != m_lines) {
                m_lines = lines;
                update();
            }
            m_timer.start();
        });
}

void OverviewRail::refresh()
{
    connectDocument();
    rebuildFrom(m_doc);
    update();
}

void OverviewRail::setDocument(QQuickTextDocument *d)
{
    if (m_quickDoc == d)
        return;
    m_quickDoc = d;
    refresh();
    emit documentChanged();
}

void OverviewRail::setLineCount(qint64 n)
{
    if (m_lineCountProp == n)
        return;
    m_lineCountProp = n;
    if (!m_doc)
        rebuildFromProps();
    update();
    emit lineCountChanged();
}

void OverviewRail::setMarks(const QVariantList &l)
{
    m_marksProp = l;
    if (!m_doc)
        m_bookmarks = toLines(l);
    update();
    emit marksChanged();
}

void OverviewRail::setMatchPositions(const QList<int> &l)
{
    if (l.isEmpty() && m_positionsProp.isEmpty())
        return;
    m_positionsProp = l;
    if (m_doc)
        rebuildMatches(m_doc);
    else
        m_matches.clear();
    update();
    emit matchPositionsChanged();
}

void OverviewRail::setMatchLines(const QVariantList &l)
{
    m_matchLinesProp = l;
    if (!m_doc)
        m_matches = toLines(l);
    update();
    emit matchLinesChanged();
}

#define RAIL_SETTER(Name, member, Type, Sig) \
    void OverviewRail::set##Name(Type v) \
    { \
        if (member == v) \
            return; \
        member = v; \
        update(); \
        emit Sig(); \
    }
RAIL_SETTER(FirstVisibleLine, m_first, qreal, firstVisibleLineChanged)
RAIL_SETTER(LastVisibleLine, m_last, qreal, lastVisibleLineChanged)
RAIL_SETTER(SelectionFirstLine, m_selFirst, int, selectionFirstLineChanged)
RAIL_SETTER(SelectionLastLine, m_selLast, int, selectionLastLineChanged)
RAIL_SETTER(Color, m_color, const QColor &, colorChanged)
RAIL_SETTER(AccentColor, m_accent, const QColor &, accentColorChanged)
RAIL_SETTER(MatchColor, m_match, const QColor &, matchColorChanged)
RAIL_SETTER(InkColor, m_ink, const QColor &, inkColorChanged)
RAIL_SETTER(BackgroundColor, m_bg, const QColor &, backgroundColorChanged)
RAIL_SETTER(LineColor, m_line, const QColor &, lineColorChanged)
RAIL_SETTER(Font, m_font, const QFont &, fontChanged)
#undef RAIL_SETTER

void OverviewRail::jumpTo(qreal y)
{
    emit jumpRequested(yToLine(y, m_lines, kPad, height() - 2 * kPad));
}

void OverviewRail::mousePressEvent(QMouseEvent *e) { jumpTo(e->position().y()); }
void OverviewRail::mouseMoveEvent(QMouseEvent *e) { jumpTo(e->position().y()); }

void OverviewRail::paint(QPainter *p)
{
    const qreal w = width(), h = height();
    const qreal top = kPad, span = std::max<qreal>(1, h - 2 * kPad);
    const qint64 n = m_lines;
    auto Y = [&](qreal line) { return lineToY(line, n, top, span); };

    p->setRenderHint(QPainter::Antialiasing, false);
    p->fillRect(QRectF(0, 0, w, h), m_bg);
    p->fillRect(QRectF(0, 0, 1, h), m_line);

    // Scale ticks and labels.
    QFont f = m_font;
    if (f.pixelSize() < 13)
        f.setPixelSize(13);
    p->setFont(f);
    const QFontMetrics fm(f);
    const qint64 step = tickStep(n, span, kMinLabelGap);
    QVector<qint64> labels{1};
    for (qint64 v = step; v < n; v += step)
        labels.append(v);
    if (n > 1)
        labels.append(n);
    const qreal yFirst = Y(0), yLast = Y(n - 1);
    for (int i = 0; i < labels.size(); ++i) {
        const qint64 label = labels[i];
        const bool isFirst = i == 0, isLast = i == labels.size() - 1 && n > 1;
        const qreal y = Y(label - 1);
        if (!isFirst && !isLast && (y - yFirst < kMinLabelGap || yLast - y < kMinLabelGap))
            continue;
        if (isLast && yLast - yFirst < kMinLabelGap / 2)
            continue;
        p->fillRect(QRectF(38, std::floor(y), 8, 1), m_color);
        qreal ty = y - fm.height() / 2.0;
        if (isFirst)
            ty = y;
        else if (isLast)
            ty = y - fm.height();
        p->setPen(m_color);
        p->drawText(QRectF(2, ty, 32, fm.height()), Qt::AlignRight | Qt::AlignVCenter | Qt::TextSingleLine,
                    groupDigits(label));
    }

    // Find matches: at most one bar per pixel row.
    qint64 lastRow = -1;
    for (qint64 line : m_matches) {
        const qint64 row = qint64(std::floor(Y(line)));
        if (row == lastRow)
            continue;
        lastRow = row;
        p->fillRect(QRectF(68, row - 1, 10, 2), m_match);
    }

    // Bookmarks.
    lastRow = -1;
    for (qint64 line : m_bookmarks) {
        const qint64 row = qint64(std::floor(Y(line)));
        if (row == lastRow)
            continue;
        lastRow = row;
        p->fillRect(QRectF(58, row - 1, 14, 3), m_accent);
    }

    // Selection bracket.
    if (m_selFirst >= 0 && m_selLast >= m_selFirst) {
        const qreal y0 = std::floor(Y(m_selFirst));
        const qreal y1 = std::max(y0 + 4, std::floor(Y(std::min<qint64>(m_selLast + 1, n - 1))));
        p->fillRect(QRectF(50, y0, 6, 2), m_accent);
        p->fillRect(QRectF(50, y0, 2, y1 - y0), m_accent);
        p->fillRect(QRectF(50, y1 - 2, 6, 2), m_accent);
    }

    // Viewport box.
    {
        const qreal y0 = Y(std::clamp<qreal>(m_first, 0, n - 1));
        qreal y1 = Y(std::clamp<qreal>(m_last, 0, n - 1));
        y1 = std::max(y1, y0 + 6);
        p->setRenderHint(QPainter::Antialiasing, true);
        QPen pen(m_ink);
        pen.setWidthF(1);
        p->setPen(pen);
        p->setBrush(Qt::NoBrush);
        p->drawRoundedRect(QRectF(34.5, std::floor(y0) + 0.5, w - 2 - 34 - 1, std::round(y1 - y0) - 1), 2, 2);
    }
}
