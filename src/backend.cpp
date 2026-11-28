#include "backend.h"

#include "fileops.h"
#include "lineindex.h"
#include "portalfilepicker.h"
#include "textmodel.h"

#include <QClipboard>
#include <QDateTime>
#include <QDesktopServices>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QGuiApplication>
#include <QUrl>
#include <QtConcurrent>

#include <algorithm>
#include <cstring>

namespace {

constexpr int kMaxDisplayMatches = 5000;
constexpr qint64 kMaxMatchLines = 1000000;
constexpr qint64 kClipboardLimit = 4LL << 20;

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

bool readExact(QFile &file, char *data, qint64 length)
{
    qint64 total = 0;
    while (total < length) {
        const qint64 got = file.read(data + total, length - total);
        if (got <= 0)
            return false;
        total += got;
    }
    return true;
}

bool containsBytes(const char *haystack, int haystackLength, const char *needle, int needleLength)
{
    if (needleLength <= 0)
        return true;
    if (haystackLength < needleLength)
        return false;
    // The whole line is the search range: a line that is exactly the needle
    // must match, and std::search only reports matches that fit inside it.
    const char *end = haystack + haystackLength;
    return std::search(haystack, end, needle, needle + needleLength) != end;
}

bool isWordChar(QChar character)
{
    return character.isLetterOrNumber() || character == QLatin1Char('_');
}

} // namespace

Backend::Backend(QObject *parent)
    : QObject(parent)
{
    m_model = new TextModel(this);
    m_picker = new PortalFilePicker(this);
    connect(m_picker, &PortalFilePicker::picked, this, &Backend::openFile);
    connect(m_picker, &PortalFilePicker::failed, this, [this](const QString &message) {
        setError(message);
    });
}

Backend::~Backend() = default;

QObject *Backend::model() const
{
    return m_model;
}

bool Backend::hasFile() const
{
    return m_model && m_model->lineIndex() && m_model->lineIndex()->isOpen();
}

QString Backend::fileName() const
{
    return m_path.isEmpty() ? QString() : QFileInfo(m_path).fileName();
}

QString Backend::fileDetails() const
{
    if (!hasFile())
        return QString();
    const QFileInfo info(m_path);
    return QStringLiteral("%1 · %2 lines")
        .arg(humanSize(info.size()), TextModel::formatNumber(m_model->lineIndex()->lineCount()));
}

qint64 Backend::lineCount() const
{
    return hasFile() ? m_model->lineIndex()->lineCount() : 0;
}

int Backend::markCount() const
{
    return m_model ? m_model->markCount() : 0;
}

void Backend::setBusy(bool busy)
{
    if (m_busy == busy)
        return;
    m_busy = busy;
    if (!busy) {
        m_progress = 1.0;
        emit progressChanged();
    }
    emit busyChanged();
}

void Backend::setStatus(const QString &status)
{
    if (m_status == status)
        return;
    m_status = status;
    emit statusChanged();
}

void Backend::setError(const QString &error)
{
    m_error = error;
    emit errorChanged();
}

void Backend::postProgress(double fraction, const QString &text)
{
    const qint64 now = QDateTime::currentMSecsSinceEpoch();
    if (now - m_lastProgress.loadRelaxed() < 80)
        return;
    m_lastProgress.storeRelaxed(now);

    QMetaObject::invokeMethod(this, [this, fraction, text] {
        m_progress = fraction;
        m_progressText = text;
        emit progressChanged();
    }, Qt::QueuedConnection);
}

void Backend::openFile(const QString &path)
{
    if (m_busy)
        return;

    const QFileInfo info(path);
    if (!info.exists() || !info.isFile()) {
        setError(tr("There is no file at %1").arg(path));
        return;
    }

    setError({});
    setStatus({});
    m_path = info.absoluteFilePath();
    m_matches.clear();
    m_matchLines.clear();
    m_totalMatches = 0;
    m_matchesTruncated = false;
    emit matchesChanged();
    emit fileChanged();

    setBusy(true);
    m_cancel.storeRelaxed(0);
    m_progress = 0;
    m_progressText = tr("Indexing lines");
    emit progressChanged();

    const QString file = m_path;
    QtConcurrent::run([this, file] {
        auto index = std::make_shared<LineIndex>();
        const bool ok = index->build(file, [this](qint64 done, qint64 total) {
            postProgress(total > 0 ? double(done) / double(total) : 0.0, tr("Indexing lines"));
            return m_cancel.loadRelaxed() == 0;
        });

        QMetaObject::invokeMethod(this, [this, index, ok, file] {
            setBusy(false);
            if (!ok) {
                if (m_cancel.loadRelaxed())
                    setStatus(tr("Cancelled."));
                else
                    setError(tr("Cannot read %1").arg(file));
                return;
            }
            m_model->setIndex(index);
            emit fileChanged();
            emit marksChanged();
            setStatus(tr("Opened %1").arg(QFileInfo(file).fileName()));
            emit requestGoToLine(0);
        }, Qt::QueuedConnection);
    });
}

void Backend::openWithPicker()
{
    m_picker->open();
}

void Backend::openExternally()
{
    if (hasFile())
        QDesktopServices::openUrl(QUrl::fromLocalFile(m_path));
}

void Backend::cancel()
{
    m_cancel.storeRelaxed(1);
}

void Backend::reloadIndex(const QString &message, bool clearMarks)
{
    setBusy(true);
    m_cancel.storeRelaxed(0);
    m_progress = 0;
    m_progressText = tr("Indexing lines");
    emit progressChanged();

    const QString path = m_path;
    QtConcurrent::run([this, path, message, clearMarks] {
        auto index = std::make_shared<LineIndex>();
        const bool ok = index->build(path, [this](qint64 done, qint64 total) {
            postProgress(total > 0 ? double(done) / double(total) : 0.0, tr("Indexing lines"));
            return m_cancel.loadRelaxed() == 0;
        });

        QMetaObject::invokeMethod(this, [this, index, ok, message, clearMarks] {
            setBusy(false);
            if (!ok) {
                setError(tr("The file changed and cannot be read again."));
                return;
            }
            if (clearMarks)
                m_model->clearMarks();
            m_model->setIndex(index);
            emit fileChanged();
            emit marksChanged();
            setStatus(message);
            emit requestGoToLine(0);
        }, Qt::QueuedConnection);
    });
}

void Backend::sortLines(bool descending)
{
    if (!hasFile() || m_busy)
        return;

    setError({});
    setBusy(true);
    m_cancel.storeRelaxed(0);
    m_progress = 0;
    m_progressText = tr("Sorting");
    emit progressChanged();

    const QString path = m_path;
    QtConcurrent::run([this, path, descending] {
        const FileOps::Result result = FileOps::sortFile(
            path, descending,
            [this](double fraction, const QString &phase) { postProgress(fraction, phase); },
            [this] { return m_cancel.loadRelaxed() != 0; });

        QMetaObject::invokeMethod(this, [this, result, descending] {
            if (!result.ok) {
                setBusy(false);
                if (result.cancelled)
                    setStatus(tr("Cancelled."));
                else
                    setError(result.error);
                return;
            }
            reloadIndex(tr("Sorted %1 lines %2.")
                            .arg(TextModel::formatNumber(result.linesOut),
                                 descending ? tr("descending") : tr("ascending")),
                        false);
        }, Qt::QueuedConnection);
    });
}

void Backend::removeDuplicates()
{
    if (!hasFile() || m_busy)
        return;

    setError({});
    setBusy(true);
    m_cancel.storeRelaxed(0);
    m_progress = 0;
    m_progressText = tr("Removing duplicates");
    emit progressChanged();

    const QString path = m_path;
    QtConcurrent::run([this, path] {
        const FileOps::Result result = FileOps::dedupeFile(
            path,
            [this](double fraction, const QString &phase) { postProgress(fraction, phase); },
            [this] { return m_cancel.loadRelaxed() != 0; });

        QMetaObject::invokeMethod(this, [this, result] {
            if (!result.ok) {
                setBusy(false);
                if (result.cancelled)
                    setStatus(tr("Cancelled."));
                else
                    setError(result.error);
                return;
            }
            const qint64 removed = result.linesIn - result.linesOut;
            reloadIndex(tr("Removed %1 duplicate lines. The file is now sorted.")
                            .arg(TextModel::formatNumber(removed)),
                        false);
        }, Qt::QueuedConnection);
    });
}

void Backend::toggleMark(qint64 line)
{
    if (!m_model || !m_model->lineIndex() || !m_model->lineIndex()->hasLine(line))
        return;
    m_model->setMarked(line, !m_model->isMarked(line));
    emit marksChanged();
}

void Backend::markAllMatches()
{
    if (!m_model || m_matchLines.isEmpty())
        return;
    m_model->addMarks(m_matchLines);
    emit marksChanged();
    setStatus(tr("Marked %1 lines.").arg(TextModel::formatNumber(m_matchLines.size())));
}

void Backend::clearMarks()
{
    if (!m_model)
        return;
    m_model->clearMarks();
    emit marksChanged();
    setStatus(tr("Marks cleared."));
}

void Backend::copyMarked()
{
    if (!hasFile() || m_busy)
        return;

    const QVector<qint64> lines = m_model->sortedMarks();
    if (lines.isEmpty()) {
        setStatus(tr("Nothing is marked. Press Ctrl+B on a line to mark it."));
        return;
    }

    const QString path = m_path;
    const QString output = path + QStringLiteral(".marked.txt");

    setError({});
    setBusy(true);
    m_cancel.storeRelaxed(0);
    m_progress = 0;
    m_progressText = tr("Copying marked lines");
    emit progressChanged();

    QtConcurrent::run([this, path, lines, output] {
        const FileOps::Result result = FileOps::extractLines(
            path, lines, output,
            [this](double fraction, const QString &phase) { postProgress(fraction, phase); },
            [this] { return m_cancel.loadRelaxed() != 0; });

        QMetaObject::invokeMethod(this, [this, result, output, count = lines.size()] {
            setBusy(false);
            if (!result.ok) {
                if (result.cancelled)
                    setStatus(tr("Cancelled."));
                else
                    setError(result.error);
                return;
            }

            QString message = tr("Saved %1 marked lines to %2")
                                  .arg(TextModel::formatNumber(count), QFileInfo(output).fileName());
            if (result.bytesOut <= kClipboardLimit) {
                QFile file(output);
                if (file.open(QIODevice::ReadOnly)) {
                    QGuiApplication::clipboard()->setText(QString::fromUtf8(file.readAll()));
                    message += tr(" and copied them to the clipboard.");
                }
            } else {
                message += tr(". They are too large for the clipboard.");
            }
            setStatus(message);
        }, Qt::QueuedConnection);
    });
}

void Backend::cutMarked()
{
    if (!hasFile() || m_busy)
        return;

    const QVector<qint64> lines = m_model->sortedMarks();
    if (lines.isEmpty()) {
        setStatus(tr("Nothing is marked. Press Ctrl+B on a line to mark it."));
        return;
    }

    const QString path = m_path;

    setError({});
    setBusy(true);
    m_cancel.storeRelaxed(0);
    m_progress = 0;
    m_progressText = tr("Removing marked lines");
    emit progressChanged();

    QtConcurrent::run([this, path, lines] {
        const FileOps::Result result = FileOps::removeLines(
            path, lines,
            [this](double fraction, const QString &phase) { postProgress(fraction, phase); },
            [this] { return m_cancel.loadRelaxed() != 0; });

        QMetaObject::invokeMethod(this, [this, result, count = lines.size()] {
            if (!result.ok) {
                setBusy(false);
                if (result.cancelled)
                    setStatus(tr("Cancelled."));
                else
                    setError(result.error);
                return;
            }
            m_model->clearMarks();
            reloadIndex(tr("Removed %1 marked lines. The original is kept as .bak.")
                            .arg(TextModel::formatNumber(count)),
                        true);
        }, Qt::QueuedConnection);
    });
}

void Backend::find(const QString &text, bool caseSensitive, bool wholeWord)
{
    if (!hasFile() || text.isEmpty() || m_finding || m_busy)
        return;

    const auto index = m_model->lineIndex();
    const QVector<LineIndex::Block> blocks = index->blocks();
    const qint64 size = index->size();
    const bool latin1 = index->latin1();
    const QString path = m_path;

    m_matches.clear();
    m_matchLines.clear();
    m_totalMatches = 0;
    m_matchesTruncated = false;
    m_finding = true;
    m_cancel.storeRelaxed(0);
    m_lastProgress.storeRelaxed(0);
    emit matchesChanged();
    emit findingChanged();

    const QByteArray needle = text.toUtf8();
    const bool fast = caseSensitive && !wholeWord;

    QtConcurrent::run([this, path, blocks, size, latin1, needle, text, fast, caseSensitive, wholeWord] {
        QFile file(path);
        if (!file.open(QIODevice::ReadOnly)) {
            QMetaObject::invokeMethod(this, [this] {
                m_finding = false;
                emit findingChanged();
                setError(tr("Cannot read the file."));
            }, Qt::QueuedConnection);
            return;
        }

        QByteArray buffer;
        QVector<QPair<qint64, QString>> batch;
        QVector<qint64> batchLines;
        qint64 lastPost = 0;

        auto flushBatch = [&](bool force) {
            if (batch.isEmpty())
                return;
            const qint64 now = QDateTime::currentMSecsSinceEpoch();
            if (!force && now - lastPost < 150)
                return;
            lastPost = now;

            QMetaObject::invokeMethod(this, [this, batch, batchLines] {
                m_totalMatches += batch.size();
                for (const auto &match : batch) {
                    if (m_matches.size() < kMaxDisplayMatches)
                        m_matches.append(match);
                }
                for (qint64 line : batchLines) {
                    if (m_matchLines.size() < kMaxMatchLines)
                        m_matchLines.append(line);
                    else
                        m_matchesTruncated = true;
                }
                emit matchesChanged();
            }, Qt::QueuedConnection);

            batch.clear();
            batchLines.clear();
        };

        for (int b = 0; b < blocks.size(); ++b) {
            if (m_cancel.loadRelaxed())
                break;

            const qint64 start = blocks.at(b).offset;
            const qint64 end = (b + 1 < blocks.size()) ? blocks.at(b + 1).offset : size;
            const qint64 length = end - start;
            if (length <= 0)
                continue;

            buffer.resize(int(length));
            if (!file.seek(start) || !readExact(file, buffer.data(), length))
                break;

            const char *data = buffer.constData();
            const int total = buffer.size();
            int position = 0;
            qint64 lineNumber = blocks.at(b).firstLine;

            while (position < total) {
                const char *newline = static_cast<const char *>(
                    memchr(data + position, '\n', size_t(total - position)));
                const int lineEnd = newline ? int(newline - data) : total;
                const int lineLength = lineEnd - position;

                bool matched = false;
                if (fast) {
                    matched = containsBytes(data + position, lineLength, needle.constData(), needle.size());
                } else {
                    QByteArray slice(data + position, lineLength);
                    if (slice.endsWith('\r'))
                        slice.chop(1);
                    const QString line = LineIndex::decode(slice, latin1);
                    const Qt::CaseSensitivity sensitivity =
                        caseSensitive ? Qt::CaseSensitive : Qt::CaseInsensitive;

                    if (wholeWord) {
                        int from = 0;
                        while (true) {
                            const int at = line.indexOf(text, from, sensitivity);
                            if (at < 0)
                                break;
                            const bool before = at == 0 || !isWordChar(line.at(at - 1));
                            const int after = at + int(text.size());
                            const bool afterOk = after >= line.size() || !isWordChar(line.at(after));
                            if (before && afterOk) {
                                matched = true;
                                break;
                            }
                            from = at + 1;
                        }
                    } else {
                        matched = line.contains(text, sensitivity);
                    }
                }

                if (matched) {
                    QByteArray slice(data + position, lineLength);
                    if (slice.endsWith('\r'))
                        slice.chop(1);
                    batch.append({lineNumber, LineIndex::decode(slice.left(240), latin1)});
                    batchLines.append(lineNumber);
                }

                ++lineNumber;
                if (!newline)
                    break;
                position = lineEnd + 1;
            }

            postProgress(double(end) / double(qMax<qint64>(1, size)), tr("Searching"));
            flushBatch(false);
        }

        flushBatch(true);

        QMetaObject::invokeMethod(this, [this] {
            m_finding = false;
            emit findingChanged();
            emit matchesChanged();
            emit findFinished();
            if (m_cancel.loadRelaxed())
                setStatus(tr("Search cancelled."));
            else if (m_totalMatches == 0)
                setStatus(tr("No matches."));
            else
                setStatus(tr("%1 matching lines.").arg(TextModel::formatNumber(m_totalMatches)));
        }, Qt::QueuedConnection);
    });
}

void Backend::clearFind()
{
    m_matches.clear();
    m_matchLines.clear();
    m_totalMatches = 0;
    m_matchesTruncated = false;
    emit matchesChanged();
}

qint64 Backend::matchNumber(int index) const
{
    if (index < 0 || index >= m_matches.size())
        return 0;
    return m_matches.at(index).first + 1;
}

QString Backend::matchText(int index) const
{
    if (index < 0 || index >= m_matches.size())
        return QString();
    return m_matches.at(index).second;
}

QString Backend::lineText(qint64 line) const
{
    if (!m_model || !m_model->lineIndex())
        return QString();
    return m_model->lineIndex()->line(line);
}

void Backend::copyText(const QString &text)
{
    QGuiApplication::clipboard()->setText(text);
}
