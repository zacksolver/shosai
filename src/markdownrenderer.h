#pragma once

#include <QString>
#include <QVariantMap>

#include <memory>

class QTextDocument;

// Turns Markdown into styled rich text for the preview pane: sized, coloured
// headings, tinted code blocks, quotes, tables with borders, coloured links.
// The style map carries the colours and sizes (keys: foreground, muted, accent,
// heading2, heading3, code, codeBackground, link, quote, border, fontSize,
// fontFamily, monoFamily), so the preview follows the theme and the editor.
namespace MarkdownRenderer {

std::unique_ptr<QTextDocument> build(const QString &markdown, const QVariantMap &style);
QString toHtml(const QString &markdown, const QVariantMap &style);

} // namespace MarkdownRenderer
