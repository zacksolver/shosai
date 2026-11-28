#include "lineindex.h"

#include <QStringDecoder>

#include <cstring>

namespace {

// Blocks are cut after a newline so every block starts at a line start. Only a
// single line longer than kMaxBlock gets split, which real text never does.
constexpr qint64 kBlock = 1 << 20;
constexpr qint64 kMaxBlock = 8 << 20;
constexpr qint64 kGrow = 64 << 10;

qint64 readExact(QFile &file, char *data, qint64 length)
{
    qint64 total = 0;
    while (total < length) {
        const qint64 got = file.read(data + total, length - total);
        if (got <= 0)
            break;
        total += got;
    }
    return total;
}

bool validUtf8(const QByteArray &bytes)
{
    QStringDecoder decoder(QStringDecoder::Utf8);
    decoder.decode(bytes);
    return !decoder.hasError();
}

} // namespace

bool LineIndex::build(const QString &path, const Progress &progress)
{
    close();
    m_path = path;
    m_file.setFileName(path);
    if (!m_file.open(QIODevice::ReadOnly))
        return false;

    m_size = m_file.size();
    m_blocks.clear();
    m_lineCount = 0;
    m_cachedBlock = -1;
    m_blockData.clear();
    m_lineStarts.clear();
    m_latin1 = false;

    if (m_size == 0)
        return true;

    QByteArray buffer;
    buffer.reserve(int(kMaxBlock));

    qint64 offset = 0;
    qint64 firstLine = 0;
    bool checkedEncoding = false;

    while (offset < m_size) {
        const qint64 start = offset;
        buffer.clear();
        const qint64 want = qMin(kBlock, m_size - offset);
        buffer.resize(int(want));
        const qint64 got = readExact(m_file, buffer.data(), want);
        if (got <= 0)
            break;
        buffer.resize(int(got));
        offset += got;

        while (offset < m_size && !buffer.endsWith('\n') && buffer.size() < kMaxBlock) {
            const qint64 more = qMin(kGrow, m_size - offset);
            const int old = buffer.size();
            buffer.resize(old + int(more));
            const qint64 extra = readExact(m_file, buffer.data() + old, more);
            if (extra <= 0) {
                buffer.resize(old);
                break;
            }
            buffer.resize(old + int(extra));
            offset += extra;
        }

        if (!checkedEncoding) {
            m_latin1 = !validUtf8(buffer);
            checkedEncoding = true;
        }

        m_blocks.append(Block{start, firstLine});

        qint64 newlines = 0;
        const char *p = buffer.constData();
        const char *end = p + buffer.size();
        while (p < end) {
            const char *q = static_cast<const char *>(memchr(p, '\n', size_t(end - p)));
            if (!q)
                break;
            ++newlines;
            p = q + 1;
        }

        firstLine += newlines;
        m_lineCount = firstLine;

        if (progress && (m_blocks.size() % 4 == 0 || offset >= m_size)) {
            if (!progress(offset, m_size)) {
                close();
                return false;
            }
        }
    }

    // A file that does not end with a newline still has one more line.
    if (m_file.seek(m_size - 1)) {
        char last = 0;
        if (m_file.read(&last, 1) == 1 && last != '\n')
            ++m_lineCount;
    }
    return true;
}

void LineIndex::close()
{
    m_file.close();
    m_path.clear();
    m_size = 0;
    m_lineCount = 0;
    m_blocks.clear();
    m_cachedBlock = -1;
    m_blockData.clear();
    m_lineStarts.clear();
}

qint64 LineIndex::blockFor(qint64 line) const
{
    int low = 0;
    int high = m_blocks.size() - 1;
    int found = 0;
    while (low <= high) {
        const int mid = (low + high) / 2;
        if (m_blocks.at(mid).firstLine <= line) {
            found = mid;
            low = mid + 1;
        } else {
            high = mid - 1;
        }
    }
    return found;
}

bool LineIndex::loadBlock(int block) const
{
    if (m_cachedBlock == block)
        return true;
    m_cachedBlock = -1;
    if (block < 0 || block >= m_blocks.size())
        return false;

    const qint64 start = m_blocks.at(block).offset;
    const qint64 end = (block + 1 < m_blocks.size()) ? m_blocks.at(block + 1).offset : m_size;
    const qint64 length = end - start;
    if (length <= 0)
        return false;

    m_blockData.resize(int(length));
    if (!m_file.seek(start))
        return false;
    if (readExact(m_file, m_blockData.data(), length) != length)
        return false;

    m_lineStarts.clear();
    m_lineStarts.reserve(int(length / 32) + 16);
    m_lineStarts.append(0);
    for (int i = 0; i < m_blockData.size(); ++i) {
        if (m_blockData.at(i) == '\n' && i + 1 < m_blockData.size())
            m_lineStarts.append(i + 1);
    }

    m_cachedBlock = block;
    return true;
}

QString LineIndex::decode(const QByteArray &bytes, bool latin1)
{
    return latin1 ? QString::fromLatin1(bytes) : QString::fromUtf8(bytes);
}

QString LineIndex::line(qint64 index, int maxChars) const
{
    if (!hasLine(index))
        return {};
    const qint64 block = blockFor(index);
    if (!loadBlock(int(block)))
        return {};

    const qint64 local = index - m_blocks.at(int(block)).firstLine;
    if (local < 0 || local >= m_lineStarts.size())
        return {};

    qint64 start = m_lineStarts.at(int(local));
    qint64 end = (local + 1 < m_lineStarts.size()) ? m_lineStarts.at(int(local + 1)) - 1 : m_blockData.size();
    // The last line of a block ends at the block end, which still holds its
    // newline (and carriage return on Windows files).
    while (end > start && (m_blockData.at(int(end - 1)) == '\n' || m_blockData.at(int(end - 1)) == '\r'))
        --end;
    if (end < start)
        end = start;

    qint64 length = end - start;
    const bool truncated = length > maxChars;
    if (truncated)
        length = maxChars;

    QString text = decode(m_blockData.mid(int(start), int(length)), m_latin1);
    if (truncated)
        text += QChar(0x2026);
    return text;
}

QByteArray LineIndex::rawLine(qint64 index) const
{
    if (!hasLine(index))
        return {};
    const qint64 block = blockFor(index);
    if (!loadBlock(int(block)))
        return {};

    const qint64 local = index - m_blocks.at(int(block)).firstLine;
    if (local < 0 || local >= m_lineStarts.size())
        return {};

    qint64 start = m_lineStarts.at(int(local));
    qint64 end = (local + 1 < m_lineStarts.size()) ? m_lineStarts.at(int(local + 1)) - 1 : m_blockData.size();
    // The last line of a block ends at the block end, which still holds its
    // newline (and carriage return on Windows files).
    while (end > start && (m_blockData.at(int(end - 1)) == '\n' || m_blockData.at(int(end - 1)) == '\r'))
        --end;
    if (end < start)
        end = start;

    return m_blockData.mid(int(start), int(end - start));
}

bool LineIndex::forEachLine(const std::function<bool(const QByteArray &, qint64)> &visit) const
{
    if (!isOpen())
        return false;

    qint64 index = 0;
    for (int block = 0; block < m_blocks.size(); ++block) {
        if (!loadBlock(block))
            return false;
        const qint64 count = m_lineStarts.size();
        for (qint64 i = 0; i < count; ++i) {
            const qint64 start = m_lineStarts.at(int(i));
            qint64 end = (i + 1 < count) ? m_lineStarts.at(int(i + 1)) - 1 : m_blockData.size();
            while (end > start && (m_blockData.at(int(end - 1)) == '\n' || m_blockData.at(int(end - 1)) == '\r'))
                --end;
            QByteArray bytes = m_blockData.mid(int(start), int(qMax<qint64>(0, end - start)));
            if (!visit(bytes, index++))
                return false;
        }
    }
    return true;
}
