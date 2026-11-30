#include "fileops.h"

#include "lineindex.h"

#include <QCoreApplication>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QSet>
#include <QStorageInfo>

#include <algorithm>
#include <cstring>
#include <queue>
#include <vector>

namespace {

constexpr qint64 kWriteBuffer = 1 << 20;
constexpr qint64 kReadBuffer = 64 << 10;

// QFile does no buffering of its own, and a syscall per line would make a
// 400-million-line file crawl.
class Writer
{
public:
    explicit Writer(QFile *file) : m_file(file) { m_buffer.reserve(int(kWriteBuffer)); }

    bool write(const char *data, qint64 length)
    {
        if (length <= 0)
            return true;
        if (m_buffer.size() + length > kWriteBuffer) {
            if (!flush())
                return false;
            if (length >= kWriteBuffer)
                return m_file->write(data, length) == length;
        }
        m_buffer.append(data, int(length));
        return true;
    }

    bool writeLine(const QByteArray &line)
    {
        return write(line.constData(), line.size()) && write("\n", 1);
    }

    bool flush()
    {
        if (m_buffer.isEmpty())
            return true;
        const bool ok = m_file->write(m_buffer) == m_buffer.size();
        m_buffer.clear();
        return ok;
    }

private:
    QFile *m_file;
    QByteArray m_buffer;
};

class Reader
{
public:
    bool open(const QString &path)
    {
        m_file.setFileName(path);
        return m_file.open(QIODevice::ReadOnly);
    }

    void close() { m_file.close(); }

    // Returns the next line without its newline or carriage return.
    bool next(QByteArray &line)
    {
        line.clear();
        while (true) {
            if (m_position < m_buffer.size()) {
                const char *base = m_buffer.constData();
                const char *found = static_cast<const char *>(
                    memchr(base + m_position, '\n', size_t(m_buffer.size() - m_position)));
                if (found) {
                    const int index = int(found - base);
                    line.append(base + m_position, index - m_position);
                    m_position = index + 1;
                    if (line.endsWith('\r'))
                        line.chop(1);
                    return true;
                }
                line.append(base + m_position, m_buffer.size() - m_position);
                m_position = m_buffer.size();
            }

            m_buffer.resize(int(kReadBuffer));
            const qint64 got = m_file.read(m_buffer.data(), kReadBuffer);
            if (got <= 0) {
                m_buffer.clear();
                m_position = 0;
                return !line.isEmpty();
            }
            m_buffer.resize(int(got));
            m_position = 0;
        }
    }

private:
    QFile m_file;
    QByteArray m_buffer;
    qint64 m_position = 0;
};

QString humanSize(qint64 bytes)
{
    static const char *units[] = {"B", "KB", "MB", "GB", "TB"};
    double value = double(bytes);
    int unit = 0;
    while (value >= 1024.0 && unit < 4) {
        value /= 1024.0;
        ++unit;
    }
    return QStringLiteral("%1 %2").arg(value, 0, 'f', unit == 0 ? 0 : 1).arg(units[unit]);
}

struct WorkDir
{
    QString path;
    bool created = false;

    bool make(const QString &base)
    {
        path = base + QStringLiteral("/.shosai-work-%1").arg(QCoreApplication::applicationPid());
        created = QDir().mkpath(path);
        return created;
    }

    ~WorkDir()
    {
        if (created)
            QDir(path).removeRecursively();
    }
};

bool enoughSpace(const QString &directory, qint64 needed, QString *error)
{
    const QStorageInfo storage(directory);
    if (storage.isValid() && storage.bytesAvailable() >= needed)
        return true;
    if (storage.isValid()) {
        *error = QStringLiteral("Not enough free space on this disk: about %1 is needed, %2 is available.")
                     .arg(humanSize(needed), humanSize(storage.bytesAvailable()));
    } else {
        *error = QStringLiteral("Cannot check free space for %1.").arg(directory);
    }
    return false;
}

// Swaps the finished file in, keeping the original as <path>.bak. The rename is
// atomic on one filesystem, so a crash leaves either the old or the new file.
bool replaceFile(const QString &path, const QString &finished, QString *error)
{
    const QString backup = path + QStringLiteral(".bak");
    QFile::remove(backup);
    if (!QFile::rename(path, backup)) {
        *error = QStringLiteral("Cannot move the original to %1.").arg(backup);
        return false;
    }
    if (!QFile::rename(finished, path)) {
        QFile::rename(backup, path);
        *error = QStringLiteral("Cannot move the new file into place.");
        return false;
    }
    return true;
}

} // namespace

namespace FileOps {

qint64 utf8Length(const QByteArray &line)
{
    qint64 count = 0;
    for (const char byte : line)
        if ((static_cast<unsigned char>(byte) & 0xC0) != 0x80)
            ++count;
    return count;
}

Result sortFile(const QString &path, SortOrder order, const Progress &progress, const Cancelled &cancelled)
{
    const bool descending = order == SortOrder::Descending;
    const bool byLength = order == SortOrder::ShortestFirst || order == SortOrder::LongestFirst;
    const bool longestFirst = order == SortOrder::LongestFirst;

    Result result;
    const QFileInfo info(path);
    const qint64 size = info.size();
    const QString directory = info.absolutePath();

    if (size <= 0) {
        result.ok = true;
        return result;
    }
    if (!enoughSpace(directory, size * 2 + (128LL << 20), &result.error))
        return result;

    WorkDir work;
    if (!work.make(directory)) {
        result.error = QStringLiteral("Cannot create a working folder next to the file.");
        return result;
    }

    // Roughly two hundred runs, whatever the file size, so the merge keeps a
    // sane number of files open and a sane amount of memory.
    const qint64 chunkBytes = qMax<qint64>(64LL << 20, size / 200);

    QStringList chunks;
    {
        Reader reader;
        if (!reader.open(path)) {
            result.error = QStringLiteral("Cannot read %1.").arg(path);
            return result;
        }

        QVector<QByteArray> lines;
        QByteArray line;
        qint64 buffered = 0;
        qint64 bytesRead = 0;
        int chunkIndex = 0;

        auto flushChunk = [&]() -> bool {
            if (lines.isEmpty())
                return true;
            if (byLength) {
                QVector<QPair<qint64, int>> keys;
                keys.reserve(lines.size());
                for (int k = 0; k < lines.size(); ++k)
                    keys.append({utf8Length(lines.at(k)), k});
                std::stable_sort(keys.begin(), keys.end(), [longestFirst](const auto &a, const auto &b) {
                    return longestFirst ? a.first > b.first : a.first < b.first;
                });
                QVector<QByteArray> ordered;
                ordered.reserve(lines.size());
                for (const auto &key : std::as_const(keys))
                    ordered.append(std::move(lines[key.second]));
                lines = std::move(ordered);
            } else if (descending) {
                std::sort(lines.begin(), lines.end(), std::greater<QByteArray>());
            } else {
                std::sort(lines.begin(), lines.end());
            }

            const QString name = QStringLiteral("%1/c%2").arg(work.path).arg(chunkIndex++, 5, 10, QChar('0'));
            QFile file(name);
            if (!file.open(QIODevice::WriteOnly))
                return false;
            Writer writer(&file);
            for (const QByteArray &item : lines) {
                result.linesIn++;
                if (!writer.writeLine(item))
                    return false;
            }
            if (!writer.flush())
                return false;
            file.close();
            chunks.append(name);
            lines.clear();
            buffered = 0;
            return true;
        };

        while (reader.next(line)) {
            bytesRead += line.size() + 1;
            buffered += line.size() + 1;
            lines.append(std::move(line));

            if (buffered >= chunkBytes) {
                if (!flushChunk()) {
                    result.error = QStringLiteral("Cannot write a temporary run next to the file.");
                    return result;
                }
                if (progress)
                    progress(0.5 * double(bytesRead) / double(size), QStringLiteral("Sorting"));
                if (cancelled && cancelled()) {
                    result.cancelled = true;
                    return result;
                }
            }
        }

        if (!flushChunk()) {
            result.error = QStringLiteral("Cannot write the last temporary run.");
            return result;
        }
    }

    if (chunks.isEmpty()) {
        result.ok = true;
        return result;
    }

    // Merge the runs. One buffered reader per run, a heap of their first lines.
    // The comparison says whether a comes out after b.
    struct Node
    {
        QByteArray line;
        int reader = 0;
        qint64 length = 0;
    };
    const auto compare = [order](const Node &a, const Node &b) {
        switch (order) {
        case SortOrder::Descending:
            return a.line < b.line;
        case SortOrder::ShortestFirst:
            return a.length != b.length ? a.length > b.length : a.reader > b.reader;
        case SortOrder::LongestFirst:
            return a.length != b.length ? a.length < b.length : a.reader > b.reader;
        case SortOrder::Ascending:
        default:
            return a.line > b.line;
        }
    };
    std::priority_queue<Node, std::vector<Node>, decltype(compare)> heap(compare);

    std::vector<std::unique_ptr<Reader>> readers;
    readers.reserve(size_t(chunks.size()));
    for (const QString &chunk : chunks) {
        auto reader = std::make_unique<Reader>();
        if (!reader->open(chunk)) {
            result.error = QStringLiteral("Cannot reopen a temporary run.");
            return result;
        }
        readers.push_back(std::move(reader));
    }

    const QString output = work.path + QStringLiteral("/out");
    QFile outFile(output);
    if (!outFile.open(QIODevice::WriteOnly)) {
        result.error = QStringLiteral("Cannot write the sorted file.");
        return result;
    }
    Writer writer(&outFile);

    QByteArray line;
    for (int i = 0; i < int(readers.size()); ++i) {
        if (readers[size_t(i)]->next(line))
            heap.push(Node{line, i, byLength ? utf8Length(line) : 0});
    }

    qint64 written = 0;
    qint64 sinceProgress = 0;
    while (!heap.empty()) {
        Node node = heap.top();
        heap.pop();

        if (!writer.writeLine(node.line)) {
            result.error = QStringLiteral("Cannot write the sorted file.");
            return result;
        }
        result.linesOut++;
        written += node.line.size() + 1;
        sinceProgress += node.line.size() + 1;

        if (readers[size_t(node.reader)]->next(line))
            heap.push(Node{line, node.reader, byLength ? utf8Length(line) : 0});

        if (sinceProgress > (32LL << 20)) {
            sinceProgress = 0;
            if (progress)
                progress(0.5 + 0.5 * double(written) / double(size), QStringLiteral("Merging"));
            if (cancelled && cancelled()) {
                result.cancelled = true;
                return result;
            }
        }
    }

    if (!writer.flush()) {
        result.error = QStringLiteral("Cannot finish the sorted file.");
        return result;
    }
    outFile.close();
    for (auto &reader : readers)
        reader->close();

    result.bytesOut = QFileInfo(output).size();
    if (!replaceFile(path, output, &result.error))
        return result;

    if (progress)
        progress(1.0, QStringLiteral("Done"));
    result.ok = true;
    return result;
}

Result dedupeFile(const QString &path, const Progress &progress, const Cancelled &cancelled)
{
    Result result;
    const QFileInfo info(path);
    const qint64 size = info.size();
    const QString directory = info.absolutePath();

    if (size <= 0) {
        result.ok = true;
        return result;
    }
    if (!enoughSpace(directory, size * 2 + (128LL << 20), &result.error))
        return result;

    WorkDir work;
    if (!work.make(directory)) {
        result.error = QStringLiteral("Cannot create a working folder next to the file.");
        return result;
    }

    const qint64 chunkBytes = qMax<qint64>(64LL << 20, size / 200);

    QStringList chunks;
    {
        Reader reader;
        if (!reader.open(path)) {
            result.error = QStringLiteral("Cannot read %1.").arg(path);
            return result;
        }

        QVector<QByteArray> lines;
        QByteArray line;
        qint64 buffered = 0;
        qint64 bytesRead = 0;
        int chunkIndex = 0;

        auto flushChunk = [&]() -> bool {
            if (lines.isEmpty())
                return true;
            std::sort(lines.begin(), lines.end());
            const QString name = QStringLiteral("%1/c%2").arg(work.path).arg(chunkIndex++, 5, 10, QChar('0'));
            QFile file(name);
            if (!file.open(QIODevice::WriteOnly))
                return false;
            Writer writer(&file);
            for (const QByteArray &item : lines) {
                result.linesIn++;
                if (!writer.writeLine(item))
                    return false;
            }
            if (!writer.flush())
                return false;
            file.close();
            chunks.append(name);
            lines.clear();
            buffered = 0;
            return true;
        };

        while (reader.next(line)) {
            bytesRead += line.size() + 1;
            buffered += line.size() + 1;
            lines.append(std::move(line));

            if (buffered >= chunkBytes) {
                if (!flushChunk()) {
                    result.error = QStringLiteral("Cannot write a temporary run next to the file.");
                    return result;
                }
                if (progress)
                    progress(0.5 * double(bytesRead) / double(size), QStringLiteral("Sorting"));
                if (cancelled && cancelled()) {
                    result.cancelled = true;
                    return result;
                }
            }
        }

        if (!flushChunk()) {
            result.error = QStringLiteral("Cannot write the last temporary run.");
            return result;
        }
    }

    struct Node
    {
        QByteArray line;
        int reader = 0;
    };
    const auto compare = [](const Node &a, const Node &b) { return a.line > b.line; };
    std::priority_queue<Node, std::vector<Node>, decltype(compare)> heap(compare);

    std::vector<std::unique_ptr<Reader>> readers;
    readers.reserve(size_t(chunks.size()));
    for (const QString &chunk : chunks) {
        auto reader = std::make_unique<Reader>();
        if (!reader->open(chunk)) {
            result.error = QStringLiteral("Cannot reopen a temporary run.");
            return result;
        }
        readers.push_back(std::move(reader));
    }

    const QString output = work.path + QStringLiteral("/out");
    QFile outFile(output);
    if (!outFile.open(QIODevice::WriteOnly)) {
        result.error = QStringLiteral("Cannot write the deduplicated file.");
        return result;
    }
    Writer writer(&outFile);

    QByteArray line;
    for (int i = 0; i < int(readers.size()); ++i) {
        if (readers[size_t(i)]->next(line))
            heap.push(Node{line, i});
    }

    QByteArray lastWritten;
    bool hasLast = false;
    qint64 written = 0;
    qint64 sinceProgress = 0;

    while (!heap.empty()) {
        Node node = heap.top();
        heap.pop();

        if (!hasLast || node.line != lastWritten) {
            if (!writer.writeLine(node.line)) {
                result.error = QStringLiteral("Cannot write the deduplicated file.");
                return result;
            }
            lastWritten = node.line;
            hasLast = true;
            result.linesOut++;
            written += node.line.size() + 1;
        }
        sinceProgress += node.line.size() + 1;

        if (readers[size_t(node.reader)]->next(line))
            heap.push(Node{line, node.reader});

        if (sinceProgress > (32LL << 20)) {
            sinceProgress = 0;
            if (progress)
                progress(0.5 + 0.5 * double(written) / double(size), QStringLiteral("Removing duplicates"));
            if (cancelled && cancelled()) {
                result.cancelled = true;
                return result;
            }
        }
    }

    if (!writer.flush()) {
        result.error = QStringLiteral("Cannot finish the deduplicated file.");
        return result;
    }
    outFile.close();
    for (auto &reader : readers)
        reader->close();

    result.bytesOut = QFileInfo(output).size();
    if (!replaceFile(path, output, &result.error))
        return result;

    if (progress)
        progress(1.0, QStringLiteral("Done"));
    result.ok = true;
    return result;
}

Result extractLines(const QString &path, const QVector<qint64> &lines, const QString &output,
                    const Progress &progress, const Cancelled &cancelled)
{
    Result result;
    LineIndex index;
    if (!index.build(path, nullptr)) {
        result.error = QStringLiteral("Cannot read %1.").arg(path);
        return result;
    }

    QFile file(output);
    if (!file.open(QIODevice::WriteOnly | QIODevice::Truncate)) {
        result.error = QStringLiteral("Cannot write %1.").arg(output);
        return result;
    }
    Writer writer(&file);

    // Written in file order whatever order the caller collected them in.
    QVector<qint64> ordered = lines;
    std::sort(ordered.begin(), ordered.end());

    for (int i = 0; i < ordered.size(); ++i) {
        if (!writer.writeLine(index.rawLine(ordered.at(i)))) {
            result.error = QStringLiteral("Cannot write %1.").arg(output);
            return result;
        }
        result.linesOut++;
        if (progress && i % 512 == 0)
            progress(double(i) / double(qMax(1, ordered.size())), QStringLiteral("Copying marked lines"));
        if (cancelled && cancelled()) {
            result.cancelled = true;
            return result;
        }
    }

    if (!writer.flush()) {
        result.error = QStringLiteral("Cannot write %1.").arg(output);
        return result;
    }
    file.close();
    result.bytesOut = QFileInfo(output).size();
    result.ok = true;
    return result;
}

Result removeLines(const QString &path, const QVector<qint64> &lines,
                   const Progress &progress, const Cancelled &cancelled)
{
    Result result;
    const QFileInfo info(path);
    const qint64 size = info.size();
    const QString directory = info.absolutePath();

    if (!enoughSpace(directory, size + (128LL << 20), &result.error))
        return result;

    QSet<qint64> marked;
    marked.reserve(lines.size());
    for (qint64 line : lines)
        marked.insert(line);

    WorkDir work;
    if (!work.make(directory)) {
        result.error = QStringLiteral("Cannot create a working folder next to the file.");
        return result;
    }

    LineIndex index;
    if (!index.build(path, nullptr)) {
        result.error = QStringLiteral("Cannot read %1.").arg(path);
        return result;
    }

    const QString output = work.path + QStringLiteral("/out");
    QFile file(output);
    if (!file.open(QIODevice::WriteOnly)) {
        result.error = QStringLiteral("Cannot write the new file.");
        return result;
    }
    Writer writer(&file);

    qint64 bytesRead = 0;
    bool writeFailed = false;
    const bool streamed = index.forEachLine([&](const QByteArray &line, qint64 number) {
        result.linesIn++;
        bytesRead += line.size() + 1;
        if (marked.contains(number)) {
            result.linesOut++;
            return true;
        }
        if (!writer.writeLine(line)) {
            writeFailed = true;
            return false;
        }
        if (progress && number % 100000 == 0)
            progress(double(bytesRead) / double(qMax<qint64>(1, size)), QStringLiteral("Removing marked lines"));
        if (cancelled && cancelled()) {
            result.cancelled = true;
            return false;
        }
        return true;
    });

    if (!streamed) {
        if (!result.cancelled)
            result.error = QStringLiteral("Cannot read %1.").arg(path);
        return result;
    }
    if (writeFailed) {
        result.error = QStringLiteral("Cannot write the new file.");
        return result;
    }
    if (!writer.flush()) {
        result.error = QStringLiteral("Cannot finish the new file.");
        return result;
    }
    file.close();

    result.bytesOut = QFileInfo(output).size();
    if (!replaceFile(path, output, &result.error))
        return result;

    if (progress)
        progress(1.0, QStringLiteral("Done"));
    result.ok = true;
    return result;
}

} // namespace FileOps
