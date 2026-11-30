#pragma once

#include <QString>
#include <QTextBlockUserData>
#include <QVector>

class QTextDocument;

// Bookmarks on editor lines. A bookmark is user data on the line's QTextBlock, so it moves with
// the line when text above it is edited, disappears with the line when the line is deleted, and
// never counts as a change to the document (no "unsaved" dot, nothing on the undo stack).
namespace Bookmarks {

class Mark : public QTextBlockUserData
{
};

bool isMarked(const QTextBlock &block);
int count(QTextDocument *doc);
bool toggle(QTextDocument *doc, int line);
void clear(QTextDocument *doc);

// Bookmarks every line containing text (same rules as the find bar); returns how many lines
// were newly bookmarked.
int markMatching(QTextDocument *doc, const QString &text, bool caseSensitive, bool wholeWord);

// The bookmarked lines (keep == true) or the others, joined with '\n'.
QString linesText(QTextDocument *doc, bool marked);

// Rewrites the document without the bookmarked lines (or keeping only them) as one undo step.
// Returns the number of lines removed.
int removeLines(QTextDocument *doc, bool removeMarked);

// The next (or previous) bookmarked line after `line`, wrapping around; -1 when there is none.
int next(QTextDocument *doc, int line, bool forward);

} // namespace Bookmarks
