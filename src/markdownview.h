#pragma once

#include <QQuickPaintedItem>
#include <QUrl>
#include <QVariantMap>

#include <memory>

class QTextDocument;

// The Markdown preview. It paints the styled document with Qt's own text
// layout, the one that draws table cells, borders and padding faithfully, and
// only the part in view, so a long README scrolls without a giant texture.
// It sits inside a Flickable: contentY scrolls it, contentHeight sizes it.
class MarkdownView : public QQuickPaintedItem
{
    Q_OBJECT
    Q_PROPERTY(QString markdown READ markdown WRITE setMarkdown NOTIFY markdownChanged)
    Q_PROPERTY(QVariantMap style READ style WRITE setStyle NOTIFY styleChanged)
    Q_PROPERTY(QUrl baseUrl READ baseUrl WRITE setBaseUrl NOTIFY baseUrlChanged)
    Q_PROPERTY(qreal contentY READ contentY WRITE setContentY NOTIFY contentYChanged)
    Q_PROPERTY(qreal maxTextWidth READ maxTextWidth WRITE setMaxTextWidth NOTIFY layoutChanged)
    Q_PROPERTY(qreal contentHeight READ contentHeight NOTIFY layoutChanged)
    Q_PROPERTY(QString hoveredLink READ hoveredLink NOTIFY hoveredLinkChanged)

public:
    explicit MarkdownView(QQuickItem *parent = nullptr);
    ~MarkdownView() override;

    QString markdown() const { return m_markdown; }
    void setMarkdown(const QString &markdown);
    QVariantMap style() const { return m_style; }
    void setStyle(const QVariantMap &style);
    QUrl baseUrl() const { return m_baseUrl; }
    void setBaseUrl(const QUrl &url);
    qreal contentY() const { return m_contentY; }
    void setContentY(qreal y);
    qreal maxTextWidth() const { return m_maxTextWidth; }
    void setMaxTextWidth(qreal width);
    qreal contentHeight() const { return m_contentHeight; }
    QString hoveredLink() const { return m_hoveredLink; }

    void paint(QPainter *painter) override;

signals:
    void markdownChanged();
    void styleChanged();
    void baseUrlChanged();
    void contentYChanged();
    void layoutChanged();
    void hoveredLinkChanged();
    void linkActivated(const QString &link);

protected:
    void geometryChange(const QRectF &newGeometry, const QRectF &oldGeometry) override;
    void hoverMoveEvent(QHoverEvent *event) override;
    void hoverLeaveEvent(QHoverEvent *event) override;
    void mousePressEvent(QMouseEvent *event) override;
    void mouseReleaseEvent(QMouseEvent *event) override;

private:
    void rebuild();
    void relayout();
    QString linkAt(const QPointF &point) const;
    QPointF origin() const;

    std::unique_ptr<QTextDocument> m_document;
    QString m_markdown;
    QVariantMap m_style;
    QUrl m_baseUrl;
    qreal m_contentY = 0;
    qreal m_maxTextWidth = 860;
    qreal m_contentHeight = 0;
    QString m_hoveredLink;
    QString m_pressedLink;
};
