#pragma once

#include <QString>
#include <QVector>

#include <functional>

// Every operation here streams the file: it reads a bounded chunk, works on it,
// writes it out, and moves on. Nothing ever holds a 20 GB file in memory.
namespace FileOps {

struct Result
{
    bool ok = false;
    bool cancelled = false;
    QString error;
    qint64 linesIn = 0;
    qint64 linesOut = 0;
    qint64 bytesOut = 0;
};

using Progress = std::function<void(double fraction, const QString &phase)>;
using Cancelled = std::function<bool()>;

// External merge sort: sorted runs on disk, then one merge. Descending uses the
// same machinery with the comparison reversed.
Result sortFile(const QString &path, bool descending, const Progress &progress, const Cancelled &cancelled);

// Remove duplicates by sorting first, then dropping adjacent equal lines. At
// this size a hash set of every line is not an option, so the file comes out
// sorted. The caller is expected to say so.
Result dedupeFile(const QString &path, const Progress &progress, const Cancelled &cancelled);

// Writes the given lines, in file order, to output. Used for "copy marked".
Result extractLines(const QString &path, const QVector<qint64> &lines, const QString &output,
                    const Progress &progress, const Cancelled &cancelled);

// Rewrites the file without the given lines, keeping the original as .bak.
Result removeLines(const QString &path, const QVector<qint64> &lines,
                   const Progress &progress, const Cancelled &cancelled);

} // namespace FileOps
