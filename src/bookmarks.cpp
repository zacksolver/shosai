#include "bookmarks.h"

#include <QStringList>
#include <QTextBlock>
#include <QTextCursor>
#include <QTextDocument>

namespace Bookmarks {

namespace {

bool isWordChar(QChar c)
{
    return c.isLetterOrNumber() || c == QLatin1Char('_');
}

bool lineMatches(const QString &line, const QString &text, Qt::CaseSensitivity sensitivity, bool wholeWord)
{
    int from = 0;
    while (true) {
        const int at = int(line.indexOf(text, from, sensitivity));
        if (at < 0)
            return false;
        if (!wholeWord)
            return true;
        const int end = at + int(text.size());
        const bool before = at == 0 || !isWordChar(line.at(at - 1));
        const bool after = end >= line.size() || !isWordChar(line.at(end));
        if (before && after)
            return true;
        from = at + 1;
    }
}

} // namespace

bool isMarked(const QTextBlock &block)
{
    return block.isValid() && dynamic_cast<Mark *>(block.userData()) != nullptr;
}

int count(QTextDocument *doc)
{
    if (!doc)
        return 0;
    int total = 0;
    for (QTextBlock block = doc->begin(); block.isValid(); block = block.next())
        if (isMarked(block))
            ++total;
    return total;
}

bool toggle(QTextDocument *doc, int line)
{
    if (!doc)
        return false;
    QTextBlock block = doc->findBlockByNumber(line);
    if (!block.isValid())
        return false;
    const bool mark = !isMarked(block);
    block.setUserData(mark ? new Mark : nullptr);
    return mark;
}

void clear(QTextDocument *doc)
{
    if (!doc)
        return;
    for (QTextBlock block = doc->begin(); block.isValid(); block = block.next())
        if (isMarked(block))
            block.setUserData(nullptr);
}

int markMatching(QTextDocument *doc, const QString &text, bool caseSensitive, bool wholeWord)
{
    if (!doc || text.isEmpty())
        return 0;
    const Qt::CaseSensitivity sensitivity = caseSensitive ? Qt::CaseSensitive : Qt::CaseInsensitive;
    int added = 0;
    for (QTextBlock block = doc->begin(); block.isValid(); block = block.next()) {
        if (isMarked(block) || !lineMatches(block.text(), text, sensitivity, wholeWord))
            continue;
        block.setUserData(new Mark);
        ++added;
    }
    return added;
}

QString linesText(QTextDocument *doc, bool marked)
{
    if (!doc)
        return {};
    QStringList lines;
    for (QTextBlock block = doc->begin(); block.isValid(); block = block.next())
        if (isMarked(block) == marked)
            lines.append(block.text());
    return lines.join(QLatin1Char('\n'));
}

int removeLines(QTextDocument *doc, bool removeMarked)
{
    if (!doc)
        return 0;
    const bool endsWithNewline = doc->lastBlock().text().isEmpty() && doc->blockCount() > 1;
    QStringList kept;
    int removed = 0;
    for (QTextBlock block = doc->begin(); block.isValid(); block = block.next()) {
        // The empty line after a final newline is not a real line: keep it out of the count.
        const bool trailing = endsWithNewline && block == doc->lastBlock();
        if (trailing)
            continue;
        if (isMarked(block) == removeMarked)
            ++removed;
        else
            kept.append(block.text());
    }
    if (removed == 0)
        return 0;

    QString text = kept.join(QLatin1Char('\n'));
    if (endsWithNewline && !kept.isEmpty())
        text.append(QLatin1Char('\n'));

    QTextCursor cursor(doc);
    cursor.beginEditBlock();
    cursor.select(QTextCursor::Document);
    cursor.insertText(text);
    cursor.endEditBlock();
    return removed;
}

int next(QTextDocument *doc, int line, bool forward)
{
    if (!doc)
        return -1;
    const int total = doc->blockCount();
    for (int step = 1; step <= total; ++step) {
        const int candidate = ((line + (forward ? step : -step)) % total + total) % total;
        if (isMarked(doc->findBlockByNumber(candidate)))
            return candidate;
    }
    return -1;
}

} // namespace Bookmarks
