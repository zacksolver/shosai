#pragma once

#include <QByteArray>
#include <QFile>
#include <QString>
#include <QVector>
#include <functional>

// Random access into a file far too large to load. One sequential pass records
// a checkpoint at every block, then a line is read by seeking to its block and
// scanning it. A 20 GB file costs a few hundred KB of index, never 20 GB of RAM.
class LineIndex
{
public:
    // Return false to abort the pass (the user pressed Cancel).
    using Progress = std::function<bool(qint64 done, qint64 total)>;

    struct Block
    {
        qint64 offset = 0;    // byte offset of the block, always a line start
        qint64 firstLine = 0; // index of the first line inside the block
    };

    bool build(const QString &path, const Progress &progress);
    void close();

    bool isOpen() const { return m_file.isOpen(); }
    QString path() const { return m_path; }
    qint64 size() const { return m_size; }
    qint64 lineCount() const { return m_lineCount; }
    bool latin1() const { return m_latin1; }
    const QVector<Block> &blocks() const { return m_blocks; }

    bool hasLine(qint64 line) const { return line >= 0 && line < m_lineCount; }

    // The line as text, capped at maxChars so one 200 MB line cannot stall the
    // view. rawLine() has no cap and is what copying and saving use.
    QString line(qint64 line, int maxChars = 4000) const;
    QByteArray rawLine(qint64 line) const;

    // Streams every line in order without holding the file in memory.
    bool forEachLine(const std::function<bool(const QByteArray &line, qint64 index)> &visit) const;

    static QString decode(const QByteArray &bytes, bool latin1);

private:
    bool loadBlock(int block) const;
    qint64 blockFor(qint64 line) const;

    mutable QFile m_file;
    QString m_path;
    qint64 m_size = 0;
    qint64 m_lineCount = 0;
    bool m_latin1 = false;
    QVector<Block> m_blocks;

    // One decoded block, so scrolling inside it never touches the disk again.
    mutable int m_cachedBlock = -1;
    mutable QByteArray m_blockData;
    mutable QVector<qint64> m_lineStarts;
};
