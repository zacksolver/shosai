#include "markdownview.h"

#include "markdownrenderer.h"

#include <QAbstractTextDocumentLayout>
#include <QCursor>
#include <QPainter>
#include <QTextDocument>

namespace {
constexpr qreal kSidePadding = 32;
constexpr qreal kTopPadding = 26;
constexpr qreal kBottomPadding = 48;
}

MarkdownView::MarkdownView(QQuickItem *parent)
    : QQuickPaintedItem(parent)
{
    setAcceptHoverEvents(true);
    setAcceptedMouseButtons(Qt::LeftButton);
    setAntialiasing(true);
}

MarkdownView::~MarkdownView() = default;

void MarkdownView::setMarkdown(const QString &markdown)
{
    if (m_markdown == markdown && m_document)
        return;
    m_markdown = markdown;
    rebuild();
    emit markdownChanged();
}

void MarkdownView::setStyle(const QVariantMap &style)
{
    if (m_style == style)
        return;
    m_style = style;
    rebuild();
    emit styleChanged();
}

void MarkdownView::setBaseUrl(const QUrl &url)
{
    if (m_baseUrl == url)
        return;
    m_baseUrl = url;
    rebuild();
    emit baseUrlChanged();
}

void MarkdownView::setContentY(qreal y)
{
    if (qFuzzyCompare(m_contentY, y))
        return;
    m_contentY = y;
    update();
    emit contentYChanged();
}

void MarkdownView::setMaxTextWidth(qreal width)
{
    if (qFuzzyCompare(m_maxTextWidth, width))
        return;
    m_maxTextWidth = width;
    relayout();
}

void MarkdownView::rebuild()
{
    m_document = MarkdownRenderer::build(m_markdown, m_style);
    if (m_baseUrl.isValid())
        m_document->setBaseUrl(m_baseUrl);
    relayout();
}

void MarkdownView::relayout()
{
    if (!m_document)
        return;
    const qreal available = qMax<qreal>(120, width() - 2 * kSidePadding);
    m_document->setTextWidth(qMin(available, m_maxTextWidth));
    m_contentHeight = m_document->size().height() + kTopPadding + kBottomPadding;
    update();
    emit layoutChanged();
}

void MarkdownView::geometryChange(const QRectF &newGeometry, const QRectF &oldGeometry)
{
    QQuickPaintedItem::geometryChange(newGeometry, oldGeometry);
    if (!qFuzzyCompare(newGeometry.width(), oldGeometry.width()))
        relayout();
}

// Top-left of the document inside the view: centred, scrolled by contentY.
QPointF MarkdownView::origin() const
{
    const qreal textWidth = m_document ? m_document->textWidth() : 0;
    const qreal x = qMax(kSidePadding, (width() - textWidth) / 2);
    return QPointF(x, kTopPadding - m_contentY);
}

void MarkdownView::paint(QPainter *painter)
{
    if (!m_document)
        return;
    const QPointF at = origin();
    painter->save();
    painter->translate(at);

    QAbstractTextDocumentLayout::PaintContext context;
    const QColor foreground(m_style.value(QStringLiteral("foreground"), QStringLiteral("#d4be98")).toString());
    const QColor border(m_style.value(QStringLiteral("border"), QStringLiteral("#3a3a3a")).toString());
    context.palette.setColor(QPalette::Text, foreground);
    context.palette.setColor(QPalette::Dark, border);
    context.palette.setColor(QPalette::Mid, border);
    context.clip = QRectF(-at.x(), -at.y(), width(), height());
    m_document->documentLayout()->draw(painter, context);
    painter->restore();
}

QString MarkdownView::linkAt(const QPointF &point) const
{
    if (!m_document)
        return {};
    return m_document->documentLayout()->anchorAt(point - origin());
}

void MarkdownView::hoverMoveEvent(QHoverEvent *event)
{
    const QString link = linkAt(event->position());
    if (link != m_hoveredLink) {
        m_hoveredLink = link;
        setCursor(link.isEmpty() ? Qt::ArrowCursor : Qt::PointingHandCursor);
        emit hoveredLinkChanged();
    }
}

void MarkdownView::hoverLeaveEvent(QHoverEvent *)
{
    if (!m_hoveredLink.isEmpty()) {
        m_hoveredLink.clear();
        unsetCursor();
        emit hoveredLinkChanged();
    }
}

void MarkdownView::mousePressEvent(QMouseEvent *event)
{
    m_pressedLink = linkAt(event->position());
    // Let the Flickable drag when the press is not on a link.
    event->setAccepted(!m_pressedLink.isEmpty());
}

void MarkdownView::mouseReleaseEvent(QMouseEvent *event)
{
    const QString link = linkAt(event->position());
    if (!link.isEmpty() && link == m_pressedLink)
        emit linkActivated(link);
    m_pressedLink.clear();
}
