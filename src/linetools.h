#pragma once

#include <QString>

// Reshaping operations on text held in the editor. The large-file versions in
// FileOps stream from disk; these work on a string so the editor can undo them.
namespace LineTools {

enum Operation {
    SortAscending = 0,   // A→Z, natural order: "file2" before "file10"
    SortDescending = 1,  // Z→A
    ShortestFirst = 2,   // by length, ties keep their original order
    LongestFirst = 3,    // by length, ties keep their original order
    RemoveDuplicates = 4,// keeps the first copy of every line, in place
    Reverse = 5,         // last line first
};

// Applies the operation to every line of text. A trailing newline stays a
// trailing newline instead of turning into an empty line that sorts to the top.
QString transform(const QString &text, int operation);

// Length the way a person counts it: characters, not UTF-16 units or bytes.
int visibleLength(const QString &line);

} // namespace LineTools
