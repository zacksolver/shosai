#include "markdownrenderer.h"

#include <QColor>
#include <QRegularExpression>
#include <QFont>
#include <QTextBlock>
#include <QTextCursor>
#include <QTextDocumentFragment>
#include <QTextDocument>
#include <QTextFrame>
#include <QTextList>
#include <QTextTable>

namespace MarkdownRenderer {

namespace {

// Opaque on purpose: Qt's HTML export writes alpha colours in a form its own
// rich-text parser reads back as black.
QColor colorFrom(const QVariantMap &style, const char *key, const char *fallback)
{
    const QString value = style.value(QString::fromLatin1(key)).toString();
    QColor color(value.isEmpty() ? QString::fromLatin1(fallback) : value);
    color.setAlpha(255);
    return color;
}

bool isCodeBlock(const QTextBlockFormat &format)
{
    return format.hasProperty(QTextFormat::BlockCodeFence) || format.nonBreakableLines()
        || format.hasProperty(QTextFormat::BlockCodeLanguage);
}

bool isQuoteBlock(const QTextBlockFormat &format)
{
    return format.property(QTextFormat::BlockQuoteLevel).toInt() > 0;
}

struct Run
{
    int start;
    int end;   // position of the last character of the last block
    bool code;
};

// Consecutive code lines become one tinted card, and consecutive quote lines
// one card with an accent bar on its left. Qt's rich text has no borders on
// paragraphs, so the cards are one-row tables.
void wrapRunsInCards(QTextDocument &doc, const QColor &codeBackground, const QColor &bar,
                     const QColor &quoteBackground)
{
    QVector<Run> runs;
    for (QTextBlock block = doc.begin(); block.isValid(); block = block.next()) {
        if (block.textList() || block.document() != &doc)
            continue;
        const QTextBlockFormat format = block.blockFormat();
        const bool code = isCodeBlock(format);
        const bool quote = !code && isQuoteBlock(format);
        if (!code && !quote)
            continue;
        const int end = block.position() + block.length() - 1;
        if (!runs.isEmpty() && runs.last().code == code && runs.last().end + 1 == block.position())
            runs.last().end = end;
        else
            runs.append({block.position(), end, code});
    }

    // Last first, so earlier positions stay valid.
    for (int r = int(runs.size()) - 1; r >= 0; --r) {
        const Run run = runs.at(r);
        QTextCursor cursor(&doc);
        cursor.setPosition(run.start);
        cursor.setPosition(run.end, QTextCursor::KeepAnchor);
        const QTextDocumentFragment fragment = cursor.selection();
        cursor.removeSelectedText();
        // The table goes after this now-empty line; keep it as thin as possible.
        QTextBlockFormat plain;
        plain.setLineHeight(1, QTextBlockFormat::FixedHeight);
        cursor.setBlockFormat(plain);

        QTextTableFormat table;
        table.setBorder(0);
        table.setCellSpacing(0);
        table.setCellPadding(0);
        table.setTopMargin(run.code ? 6 : 4);
        table.setBottomMargin(14);
        table.setWidth(QTextLength(QTextLength::PercentageLength, 100));

        QTextTable *card = nullptr;
        QTextTableCell content;
        if (run.code) {
            card = cursor.insertTable(1, 1, table);
            content = card->cellAt(0, 0);
        } else {
            table.setColumnWidthConstraints({QTextLength(QTextLength::FixedLength, 4),
                                             QTextLength(QTextLength::VariableLength, 0)});
            card = cursor.insertTable(1, 2, table);
            QTextTableCellFormat barFormat;
            barFormat.setBackground(bar);
            barFormat.setPadding(0);
            card->cellAt(0, 0).setFormat(barFormat);
            content = card->cellAt(0, 1);
        }

        QTextTableCellFormat cellFormat;
        cellFormat.setBackground(run.code ? codeBackground : quoteBackground);
        cellFormat.setTopPadding(run.code ? 12 : 8);
        cellFormat.setBottomPadding(run.code ? 12 : 8);
        cellFormat.setLeftPadding(16);
        cellFormat.setRightPadding(16);
        content.setFormat(cellFormat);

        QTextCursor inside = content.firstCursorPosition();
        inside.insertFragment(fragment);

        // The lines keep their characters' look but lose the block margins
        // and backgrounds they had as loose paragraphs.
        for (QTextBlock block = content.firstCursorPosition().block();
             block.isValid() && block.position() <= content.lastCursorPosition().position();
             block = block.next()) {
            QTextBlockFormat format = block.blockFormat();
            format.clearBackground();
            format.setTopMargin(0);
            format.setBottomMargin(run.code ? 0 : 4);
            format.setLeftMargin(0);
            format.setRightMargin(0);
            format.setTextIndent(0);
            format.setProperty(QTextFormat::BlockQuoteLevel, 0);
            format.setLineHeight(run.code ? 140 : 150, QTextBlockFormat::ProportionalHeight);
            QTextCursor fix(block);
            fix.setBlockFormat(format);
        }
    }
}

struct Range
{
    int start;
    int length;
    QTextCharFormat format;
};

void styleTables(QTextFrame *frame, const QColor &border, const QColor &headerBackground)
{
    for (QTextFrame *child : frame->childFrames()) {
        if (auto *table = qobject_cast<QTextTable *>(child)) {
            QTextTableFormat format = table->format();
            format.setBorder(1);
            format.setBorderBrush(border);
            format.setBorderStyle(QTextFrameFormat::BorderStyle_Solid);
            format.setBorderCollapse(true);
            format.setCellPadding(7);
            format.setCellSpacing(0);
            format.setTopMargin(8);
            format.setBottomMargin(14);
            table->setFormat(format);
            for (int column = 0; column < table->columns(); ++column) {
                QTextTableCell cell = table->cellAt(0, column);
                QTextCharFormat cellFormat = cell.format();
                cellFormat.setBackground(headerBackground);
                cellFormat.setFontWeight(QFont::Bold);
                cell.setFormat(cellFormat);
            }
        }
        styleTables(child, border, headerBackground);
    }
}

} // namespace

std::unique_ptr<QTextDocument> build(const QString &markdown, const QVariantMap &style)
{
    const QColor foreground = colorFrom(style, "foreground", "#d4be98");
    const QColor muted = colorFrom(style, "muted", "#7c7f74");
    const QColor accent = colorFrom(style, "accent", "#FFD60A");
    const QColor heading2 = colorFrom(style, "heading2", "#e5c07b");
    const QColor heading3 = colorFrom(style, "heading3", "#61afef");
    const QColor code = colorFrom(style, "code", "#98c379");
    const QColor codeBackground = colorFrom(style, "codeBackground", "#282c2c");
    const QColor link = colorFrom(style, "link", "#61afef");
    const QColor quote = colorFrom(style, "quote", "#a0a0a0");
    const QColor border = colorFrom(style, "border", "#3a3a3a");
    const int fontSize = qMax(8, style.value(QStringLiteral("fontSize"), 15).toInt());
    const QString fontFamily = style.value(QStringLiteral("fontFamily"), QStringLiteral("sans-serif")).toString();
    const QString monoFamily = style.value(QStringLiteral("monoFamily"), QStringLiteral("monospace")).toString();

    auto owned = std::make_unique<QTextDocument>();
    QTextDocument &doc = *owned;
    QFont base(fontFamily);
    base.setPixelSize(fontSize);
    doc.setDefaultFont(base);
    doc.setMarkdown(markdown, QTextDocument::MarkdownDialectGitHub);

    QVector<QPair<QTextBlock, QTextBlockFormat>> blockChanges;
    QVector<Range> charChanges;

    for (QTextBlock block = doc.begin(); block.isValid(); block = block.next()) {
        QTextBlockFormat bf = block.blockFormat();
        const int level = bf.headingLevel();
        const bool isCode = isCodeBlock(bf);
        const bool isQuote = isQuoteBlock(bf);

        QTextCharFormat blockChar;
        bool restyleChars = true;

        if (level > 0) {
            static const double scale[] = {1.0, 2.0, 1.55, 1.3, 1.12, 1.0, 0.92};
            blockChar.setProperty(QTextFormat::FontPixelSize, int(fontSize * scale[qBound(1, level, 6)]));
            blockChar.setFontWeight(level <= 2 ? QFont::Bold : QFont::DemiBold);
            blockChar.setForeground(level == 1 ? accent : level == 2 ? heading2 : level == 3 ? heading3 : foreground);
            bf.setTopMargin(level <= 2 ? fontSize * 1.3 : fontSize * 0.9);
            bf.setBottomMargin(level <= 2 ? fontSize * 0.6 : fontSize * 0.4);
            bf.setLineHeight(120, QTextBlockFormat::ProportionalHeight);
        } else if (isCode) {
            blockChar.setFontFamilies({monoFamily, QStringLiteral("monospace")});
            blockChar.setFontFixedPitch(true);
            blockChar.setProperty(QTextFormat::FontPixelSize, int(fontSize * 0.9));
            blockChar.setForeground(code);
            bf.setLineHeight(140, QTextBlockFormat::ProportionalHeight);
        } else if (isQuote) {
            blockChar.setForeground(quote);
            blockChar.setFontItalic(true);
            bf.setLineHeight(150, QTextBlockFormat::ProportionalHeight);
        } else if (bf.hasProperty(QTextFormat::BlockTrailingHorizontalRulerWidth)) {
            restyleChars = false;
        } else {
            blockChar.setForeground(foreground);
            bf.setLineHeight(155, QTextBlockFormat::ProportionalHeight);
            bf.setBottomMargin(block.textList() ? 3 : fontSize * 0.7);
            bf.setTopMargin(0);
        }
        blockChanges.append({block, bf});

        if (!restyleChars)
            continue;

        for (auto it = block.begin(); !it.atEnd(); ++it) {
            const QTextFragment fragment = it.fragment();
            if (!fragment.isValid())
                continue;
            QTextCharFormat cf = fragment.charFormat();
            const QTextCharFormat original = cf;
            cf.merge(blockChar);
            if (level > 0)
                cf.clearProperty(QTextFormat::FontSizeAdjustment); // else exported as "medium"
            if (level > 0 || isCode) {
                // Headings and code blocks take the block's look whole.
            } else if (original.isAnchor()) {
                cf.setForeground(link);
                cf.setFontUnderline(true);
            } else if (original.fontFixedPitch()) {
                cf.setFontFamilies({monoFamily, QStringLiteral("monospace")});
                cf.setForeground(code);
                cf.setBackground(codeBackground);
                cf.setProperty(QTextFormat::FontPixelSize, int(fontSize * 0.9));
            } else if (original.fontStrikeOut()) {
                cf.setForeground(muted);
            } else if (original.fontWeight() >= QFont::Bold) {
                cf.setFontWeight(QFont::Bold);
            }
            if (isQuote && !original.isAnchor() && !original.fontFixedPitch())
                cf.setForeground(quote);
            charChanges.append({fragment.position(), fragment.length(), cf});
        }
    }

    QTextCursor cursor(&doc);
    cursor.beginEditBlock();
    for (const auto &[block, format] : blockChanges) {
        cursor.setPosition(block.position());
        cursor.setBlockFormat(format);
    }
    for (const Range &range : charChanges) {
        cursor.setPosition(range.start);
        cursor.setPosition(range.start + range.length, QTextCursor::KeepAnchor);
        cursor.setCharFormat(range.format);
    }
    cursor.endEditBlock();

    // Paragraph spacing inside table cells would make every row tall.
    for (QTextBlock block = doc.begin(); block.isValid(); block = block.next()) {
        if (!QTextCursor(block).currentTable())
            continue;
        QTextBlockFormat format = block.blockFormat();
        format.setTopMargin(0);
        format.setBottomMargin(0);
        format.setLineHeight(130, QTextBlockFormat::ProportionalHeight);
        QTextCursor(block).setBlockFormat(format);
    }

    styleTables(doc.rootFrame(), border, codeBackground);
    wrapRunsInCards(doc, codeBackground, accent, codeBackground);

    QTextFrameFormat root = doc.rootFrame()->frameFormat();
    root.setMargin(0);
    doc.rootFrame()->setFrameFormat(root);

    return owned;
}

QString toHtml(const QString &markdown, const QVariantMap &style)
{
    // Qt writes cell padding without a unit, which its own parser then ignores.
    QString html = build(markdown, style)->toHtml();
    static const QRegularExpression padding(QStringLiteral("(padding(?:-left|-right|-top|-bottom)?:)(\\d+(?:\\.\\d+)?);"));
    html.replace(padding, QStringLiteral("\\1\\2px;"));
    return html;
}

} // namespace MarkdownRenderer
