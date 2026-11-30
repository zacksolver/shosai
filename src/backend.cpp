#include "backend.h"

#include "bookmarks.h"

#include "fileops.h"
#include "lineindex.h"
#include "linetools.h"
#include "markdownrenderer.h"
#include "portalfilepicker.h"
#include "syntaxhighlighter.h"
#include "textmodel.h"

#include <QClipboard>
#include <QDateTime>
#include <QDesktopServices>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QGuiApplication>
#include <QMetaMethod>
#include <QQuickTextDocument>
#include <QSaveFile>
#include <QTextBlock>
#include <QTimer>
#include <QTextCursor>
#include <QTextDocument>
#include <QStringDecoder>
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

// A NUL byte in the first 64 KB means this is not text for an editor.
bool looksBinary(const QString &path)
{
    QFile file(path);
    if (!file.open(QIODevice::ReadOnly))
        return false;
    const QByteArray head = file.read(64 << 10);
    return head.contains('\0');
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
    m_document = new QTextDocument(this);
    connect(m_document, &QTextDocument::modificationChanged, this, &Backend::modifiedChanged);
    // Autosave: every edit pushes the save a second further out, so typing never waits on the disk.
    m_autoSaveTimer = new QTimer(this);
    m_autoSaveTimer->setSingleShot(true);
    m_autoSaveTimer->setInterval(1000);
    connect(m_document, &QTextDocument::contentsChanged, this, [this] {
        if (m_autoSave && m_editMode)
            m_autoSaveTimer->start();
    });
    connect(m_autoSaveTimer, &QTimer::timeout, this, [this] {
        if (m_autoSave)
            saveNow();
    });
    m_highlighter = new SyntaxHighlighter(this);
    m_highlighter->setPlainDocument(m_document);
    connect(this, &Backend::languageChanged, this, [this] { m_highlighter->setLanguage(m_language); });
    m_picker = new PortalFilePicker(this);
    connect(m_picker, &PortalFilePicker::picked, this, [this](const QString &path) {
        // Inside the tabs the picked file goes to Tabs::openPaths; a lone Backend opens it itself.
        if (isSignalConnected(QMetaMethod::fromSignal(&Backend::fileChosen)))
            emit fileChosen(path);
        else
            openFile(path);
    });
    connect(m_picker, &PortalFilePicker::failed, this, [this](const QString &message) {
        setError(message);
    });
    connect(m_picker, &PortalFilePicker::savePicked, this, &Backend::saveAsChosen);
    connect(m_picker, &PortalFilePicker::saveFailed, this, [this](const QString &) {
        const QString folder = m_path.isEmpty() ? QDir::homePath() : QFileInfo(m_path).absolutePath();
        const QString name = m_path.isEmpty() ? QStringLiteral("Untitled.txt") : QFileInfo(m_path).fileName();
        emit saveAsUnavailable(folder + QLatin1Char('/') + name);
    });
}

Backend::~Backend() = default;

QObject *Backend::highlighter() const
{
    return m_highlighter;
}

bool Backend::modified() const
{
    return m_editMode && m_document->isModified();
}

bool Backend::isBlank() const
{
    return m_editMode && m_path.isEmpty() && !m_busy && !m_document->isModified() && m_document->isEmpty();
}

void Backend::markSaved()
{
    m_document->setModified(false);
}

void Backend::setViewState(const QVariantMap &state)
{
    if (state == m_viewState)
        return;
    m_viewState = state;
    emit viewStateChanged();
}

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
    if (m_path.isEmpty())
        return m_editMode ? tr("Untitled") : QString();
    return QFileInfo(m_path).fileName();
}

QString Backend::languageName() const
{
    return SyntaxHighlighter::displayName(m_language);
}

QString Backend::lineComment() const
{
    return SyntaxHighlighter::lineComment(m_language);
}

QVariantList Backend::languages() const
{
    return SyntaxHighlighter::languageList();
}

QString Backend::fileFolderUrl() const
{
    if (m_path.isEmpty())
        return QString();
    return QUrl::fromLocalFile(QFileInfo(m_path).absolutePath() + QLatin1Char('/')).toString();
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

void Backend::openFile(const QString &path, bool forceView)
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

    if (!forceView && info.size() <= kEditLimit && !looksBinary(info.absoluteFilePath())) {
        if (loadIntoEditor(info.absoluteFilePath()))
            return;
    }

    m_editMode = false;
    m_editorText.clear();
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

void Backend::sortLines(int order)
{
    order = qBound(0, order, 3);
    if (!hasFile() || m_busy)
        return;

    setError({});
    setBusy(true);
    m_cancel.storeRelaxed(0);
    m_progress = 0;
    m_progressText = tr("Sorting");
    emit progressChanged();

    const QString path = m_path;
    QtConcurrent::run([this, path, order] {
        const FileOps::Result result = FileOps::sortFile(
            path, static_cast<FileOps::SortOrder>(order),
            [this](double fraction, const QString &phase) { postProgress(fraction, phase); },
            [this] { return m_cancel.loadRelaxed() != 0; });

        QMetaObject::invokeMethod(this, [this, result, order] {
            if (!result.ok) {
                setBusy(false);
                if (result.cancelled)
                    setStatus(tr("Cancelled."));
                else
                    setError(result.error);
                return;
            }
            const QString how = order == 0 ? tr("A to Z")
                              : order == 1 ? tr("Z to A")
                              : order == 2 ? tr("shortest first")
                                           : tr("longest first");
            reloadIndex(tr("Sorted %1 lines, %2. The original is kept as .bak.")
                            .arg(TextModel::formatNumber(result.linesOut), how),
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

void Backend::copyLine(qint64 line)
{
    if (!m_model || !m_model->lineIndex() || !m_model->lineIndex()->hasLine(line))
        return;
    const auto index = m_model->lineIndex();
    QGuiApplication::clipboard()->setText(LineIndex::decode(index->rawLine(line), index->latin1()));
    setStatus(tr("Copied line %1.").arg(TextModel::formatNumber(line + 1)));
}

void Backend::closeLargeFile()
{
    if (m_model && m_model->lineIndex()) {
        m_model->setIndex(nullptr);
        emit marksChanged();
    }
    if (!m_matches.isEmpty() || m_totalMatches) {
        m_matches.clear();
        m_matchLines.clear();
        m_totalMatches = 0;
        m_matchesTruncated = false;
        emit matchesChanged();
    }
}

bool Backend::loadIntoEditor(const QString &path)
{
    QFile file(path);
    if (!file.open(QIODevice::ReadOnly)) {
        setError(tr("Cannot read %1").arg(path));
        return true; // handled: an error, not a reason to try the large view
    }
    QByteArray bytes = file.readAll();
    file.close();

    const bool bom = bytes.startsWith("\xEF\xBB\xBF");
    if (bom)
        bytes.remove(0, 3);

    QStringDecoder utf8(QStringDecoder::Utf8);
    QString text = utf8.decode(bytes);
    const bool latin1 = utf8.hasError();
    if (latin1)
        text = QString::fromLatin1(bytes);

    const bool crlf = text.contains(QLatin1String("\r\n"));
    if (crlf)
        text.replace(QLatin1String("\r\n"), QLatin1String("\n"));

    closeLargeFile();
    m_editMode = true;
    m_path = path;
    m_editorText = text;
    // Colouring past ~9 million characters costs more than it helps.
    m_highlighter->setActive(text.size() <= 9000000);
    m_crlf = crlf;
    m_latin1 = latin1;
    m_bom = bom;

    const QString firstLine = text.left(text.indexOf(QLatin1Char('\n')));
    m_language = SyntaxHighlighter::languageFor(path, firstLine.left(200));
    emit languageChanged();
    emit fileChanged();
    emit editorTextReady();
    setStatus(tr("Opened %1").arg(QFileInfo(path).fileName()));
    return true;
}

void Backend::newDocument()
{
    if (m_busy)
        return;
    closeLargeFile();
    m_editMode = true;
    m_path.clear();
    m_editorText.clear();
    m_crlf = false;
    m_latin1 = false;
    m_bom = false;
    m_language = QStringLiteral("plain");
    setError({});
    emit languageChanged();
    emit fileChanged();
    emit editorTextReady();
    setStatus(tr("New document."));
}

QString Backend::takeEditorText()
{
    QString text;
    text.swap(m_editorText);
    return text;
}

bool Backend::saveText(const QString &text)
{
    if (m_path.isEmpty())
        return false;
    return saveTextTo(m_path, text);
}

bool Backend::saveTextTo(const QString &path, const QString &text)
{
    if (path.isEmpty())
        return false;
    const QString absolute = QFileInfo(path).absoluteFilePath();

    QString out = text;
    if (m_crlf)
        out.replace(QLatin1Char('\n'), QLatin1String("\r\n"));

    // Keep a Latin-1 file Latin-1 while everything still fits in it.
    bool latin1 = m_latin1;
    if (latin1)
        latin1 = std::all_of(out.cbegin(), out.cend(), [](QChar c) { return c.unicode() < 256; });
    QByteArray bytes = latin1 ? out.toLatin1() : out.toUtf8();
    if (m_bom && !latin1)
        bytes.prepend("\xEF\xBB\xBF");

    QSaveFile file(absolute);
    if (!file.open(QIODevice::WriteOnly) || file.write(bytes) != bytes.size() || !file.commit()) {
        setError(tr("Cannot save %1: %2").arg(QFileInfo(absolute).fileName(), file.errorString()));
        return false;
    }

    const bool renamed = absolute != m_path;
    m_path = absolute;
    m_latin1 = latin1;
    m_editMode = true;
    if (renamed) {
        const QString detected = SyntaxHighlighter::languageFor(absolute, text.left(text.indexOf(QLatin1Char('\n'))).left(200));
        if (detected != QLatin1String("plain") || m_language == QLatin1String("plain")) {
            m_language = detected;
            emit languageChanged();
        }
    }
    setError({});
    emit fileChanged();
    emit saved();
    setStatus(tr("Saved %1 at %2").arg(QFileInfo(absolute).fileName(),
                                        QDateTime::currentDateTime().toString(QStringLiteral("HH:mm"))));
    return true;
}

void Backend::saveAs()
{
    const QString folder = m_path.isEmpty() ? QDir::homePath() : QFileInfo(m_path).absolutePath();
    const QString name = m_path.isEmpty() ? QStringLiteral("Untitled.txt") : QFileInfo(m_path).fileName();
    m_picker->save(name, folder);
}

void Backend::setLanguage(const QString &language)
{
    if (m_language == language)
        return;
    m_language = language;
    emit languageChanged();
}

QString Backend::transformLines(const QString &text, int operation) const
{
    return LineTools::transform(text, operation);
}

QString Backend::markdownHtml(const QString &text, const QVariantMap &style) const
{
    return MarkdownRenderer::toHtml(text, style);
}

void Backend::copyRange(QQuickTextDocument *document, int start, int end)
{
    if (!document || !document->textDocument() || end <= start)
        return;
    QTextCursor cursor(document->textDocument());
    cursor.setPosition(start);
    cursor.setPosition(end, QTextCursor::KeepAnchor);
    QString text = cursor.selectedText();
    text.replace(QChar::ParagraphSeparator, QLatin1Char('\n'));
    text.replace(QChar::LineSeparator, QLatin1Char('\n'));
    QGuiApplication::clipboard()->setText(text);
}

QString Backend::clipboardText() const
{
    QString text = QGuiApplication::clipboard()->text();
    text.replace(QLatin1String("\r\n"), QLatin1String("\n"));
    return text;
}

QList<int> Backend::findInDocument(QQuickTextDocument *document, const QString &text, bool caseSensitive,
                                   bool wholeWord, int limit) const
{
    QList<int> found;
    if (!document || !document->textDocument() || text.isEmpty())
        return found;
    // toPlainText keeps one character per position (paragraph breaks become '\n').
    const QString hay = document->textDocument()->toPlainText();
    const Qt::CaseSensitivity cs = caseSensitive ? Qt::CaseSensitive : Qt::CaseInsensitive;
    qsizetype from = 0;
    while (found.size() < limit) {
        const qsizetype at = hay.indexOf(text, from, cs);
        if (at < 0)
            break;
        from = at + text.size();
        if (wholeWord) {
            const bool before = at == 0 || !isWordChar(hay.at(at - 1));
            const bool after = at + text.size() >= hay.size() || !isWordChar(hay.at(at + text.size()));
            if (!before || !after)
                continue;
        }
        found.append(int(at));
    }
    return found;
}

void Backend::replaceText(QQuickTextDocument *document, int start, int end, const QString &text)
{
    if (!document || !document->textDocument())
        return;
    QTextDocument *doc = document->textDocument();
    const int last = qMax(0, doc->characterCount() - 1);
    start = qBound(0, start, last);
    end = qBound(start, end, last);
    QTextCursor cursor(doc);
    cursor.beginEditBlock();
    cursor.setPosition(start);
    cursor.setPosition(end, QTextCursor::KeepAnchor);
    cursor.insertText(text);
    cursor.endEditBlock();
}

namespace {
QTextDocument *docOf(QQuickTextDocument *document)
{
    return document ? document->textDocument() : nullptr;
}
} // namespace

bool Backend::toggleBookmark(QQuickTextDocument *document, int line)
{
    return Bookmarks::toggle(docOf(document), line);
}

int Backend::bookmarkMatches(QQuickTextDocument *document, const QString &text, bool caseSensitive, bool wholeWord)
{
    const int added = Bookmarks::markMatching(docOf(document), text, caseSensitive, wholeWord);
    setStatus(added == 0 ? tr("No new lines contain “%1”.").arg(text)
                         : tr("Bookmarked %1 lines containing “%2”.").arg(TextModel::formatNumber(added), text));
    return added;
}

void Backend::clearBookmarks(QQuickTextDocument *document)
{
    Bookmarks::clear(docOf(document));
    setStatus(tr("Bookmarks cleared."));
}

int Backend::bookmarkCount(QQuickTextDocument *document) const
{
    return Bookmarks::count(docOf(document));
}

int Backend::removeBookmarkedLines(QQuickTextDocument *document, bool removeMarked)
{
    const int removed = Bookmarks::removeLines(docOf(document), removeMarked);
    setStatus(removeMarked
                  ? tr("Removed %1 bookmarked lines. Ctrl+Z brings them back.").arg(TextModel::formatNumber(removed))
                  : tr("Kept only the bookmarked lines; removed %1 others. Ctrl+Z brings them back.").arg(TextModel::formatNumber(removed)));
    return removed;
}

int Backend::copyBookmarkedLines(QQuickTextDocument *document)
{
    QTextDocument *doc = docOf(document);
    const int lines = Bookmarks::count(doc);
    QGuiApplication::clipboard()->setText(Bookmarks::linesText(doc, true));
    setStatus(tr("Copied %1 bookmarked lines.").arg(TextModel::formatNumber(lines)));
    return lines;
}

int Backend::cutBookmarkedLines(QQuickTextDocument *document)
{
    QTextDocument *doc = docOf(document);
    const int lines = Bookmarks::count(doc);
    if (lines == 0) {
        setStatus(tr("Nothing is bookmarked. Ctrl+B bookmarks the current line."));
        return 0;
    }
    QGuiApplication::clipboard()->setText(Bookmarks::linesText(doc, true));
    Bookmarks::removeLines(doc, true);
    setStatus(tr("Cut %1 bookmarked lines to the clipboard. Ctrl+Z brings them back.").arg(TextModel::formatNumber(lines)));
    return lines;
}

QVariantList Backend::lineRangeSpan(QQuickTextDocument *document, int from, int to) const
{
    QTextDocument *doc = docOf(document);
    if (!doc)
        return {};
    const int count = doc->blockCount();
    if (from < 1 || to < 1 || from > count || to > count)
        return {};
    if (from > to)
        std::swap(from, to);
    const QTextBlock first = doc->findBlockByNumber(from - 1);
    const QTextBlock last = doc->findBlockByNumber(to - 1);
    const QTextBlock after = last.next();
    // QTextDocument::characterCount() counts one trailing paragraph separator the editor never shows.
    const int end = after.isValid() ? after.position() : doc->characterCount() - 1;
    return {first.position(), end};
}

int Backend::nextBookmark(QQuickTextDocument *document, int line, bool forward) const
{
    return Bookmarks::next(docOf(document), line, forward);
}

bool Backend::renameFile(const QString &newName)
{
    const QString name = newName.trimmed();
    if (m_path.isEmpty()) {
        setError(tr("This tab has no file yet; save it first."));
        return false;
    }
    if (m_busy) {
        setError(tr("Wait for the current task to finish before renaming."));
        return false;
    }
    if (name.isEmpty() || name == QLatin1String(".") || name == QLatin1String("..")
        || name.contains(QLatin1Char('/')) || name.contains(QChar(0))) {
        setError(tr("\"%1\" is not a file name.").arg(name));
        return false;
    }
    const QFileInfo old(m_path);
    const QString target = old.absoluteDir().filePath(name);
    if (target == m_path)
        return true;
    // A file of that name is never replaced (a case-only change of the same file is fine).
    const QFileInfo existing(target);
    if (existing.exists() && existing.canonicalFilePath() != old.canonicalFilePath()) {
        setError(tr("%1 already exists in this folder.").arg(name));
        return false;
    }
    if (!old.exists()) {
        setError(tr("%1 is no longer on disk; use Save as.").arg(old.fileName()));
        return false;
    }
    QFile file(m_path);
    if (!file.rename(target)) {
        setError(tr("Cannot rename %1: %2").arg(old.fileName(), file.errorString()));
        return false;
    }

    m_path = QFileInfo(target).absoluteFilePath();
    if (m_editMode) {
        const QString detected = SyntaxHighlighter::languageFor(m_path, m_document->firstBlock().text().left(200));
        if (detected != m_language) {
            m_language = detected;
            emit languageChanged();
        }
    }
    setError({});
    emit fileChanged();
    setStatus(tr("Renamed %1 to %2").arg(old.fileName(), name));
    return true;
}

void Backend::setAutoSave(bool on)
{
    if (m_autoSave == on)
        return;
    m_autoSave = on;
    if (on && modified())
        m_autoSaveTimer->start();
    else if (!on)
        m_autoSaveTimer->stop();
    emit autoSaveChanged();
}

bool Backend::saveNow()
{
    m_autoSaveTimer->stop();
    if (!m_editMode || !m_document->isModified())
        return true;
    if (m_busy)
        return false;
    QString path = m_path;
    if (path.isEmpty()) {
        if (m_document->isEmpty())
            return true;                          // nothing typed: no file for it
        path = m_newFilePath ? m_newFilePath() : QString();
        if (path.isEmpty()) {
            setError(tr("No folder to save this new file in; use Save as."));
            return false;
        }
    }
    if (!saveTextTo(path, m_document->toPlainText()))
        return false;                             // the reason is in error(); it stays unsaved
    m_document->setModified(false);
    return true;
}
