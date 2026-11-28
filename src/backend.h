#pragma once

#include <QAtomicInt>
#include <QObject>
#include <QVector>

#include <memory>

class LineIndex;
class PortalFilePicker;
class TextModel;

// The app's state and its long-running work. Every operation on a huge file is
// started here, reports progress, and can be cancelled.
class Backend : public QObject
{
    Q_OBJECT

    Q_PROPERTY(QObject *model READ model CONSTANT)
    Q_PROPERTY(bool hasFile READ hasFile NOTIFY fileChanged)
    Q_PROPERTY(QString fileName READ fileName NOTIFY fileChanged)
    Q_PROPERTY(QString filePath READ filePath NOTIFY fileChanged)
    Q_PROPERTY(QString fileDetails READ fileDetails NOTIFY fileChanged)
    Q_PROPERTY(qint64 lineCount READ lineCount NOTIFY fileChanged)
    Q_PROPERTY(int markCount READ markCount NOTIFY marksChanged)
    Q_PROPERTY(bool busy READ busy NOTIFY busyChanged)
    Q_PROPERTY(qreal progress READ progress NOTIFY progressChanged)
    Q_PROPERTY(QString progressText READ progressText NOTIFY progressChanged)
    Q_PROPERTY(QString status READ status NOTIFY statusChanged)
    Q_PROPERTY(QString error READ error NOTIFY errorChanged)
    Q_PROPERTY(bool finding READ finding NOTIFY findingChanged)
    Q_PROPERTY(int matchCount READ matchCount NOTIFY matchesChanged)
    Q_PROPERTY(qint64 totalMatches READ totalMatches NOTIFY matchesChanged)
    Q_PROPERTY(bool matchesTruncated READ matchesTruncated NOTIFY matchesChanged)

public:
    explicit Backend(QObject *parent = nullptr);
    ~Backend() override;

    QObject *model() const;

    bool hasFile() const;
    QString fileName() const;
    QString filePath() const { return m_path; }
    QString fileDetails() const;
    qint64 lineCount() const;
    int markCount() const;
    bool busy() const { return m_busy; }
    qreal progress() const { return m_progress; }
    QString progressText() const { return m_progressText; }
    QString status() const { return m_status; }
    QString error() const { return m_error; }
    bool finding() const { return m_finding; }
    int matchCount() const { return int(m_matches.size()); }
    qint64 totalMatches() const { return m_totalMatches; }
    bool matchesTruncated() const { return m_matchesTruncated; }

    Q_INVOKABLE void openFile(const QString &path);
    Q_INVOKABLE void openWithPicker();
    Q_INVOKABLE void openExternally();
    Q_INVOKABLE void cancel();

    Q_INVOKABLE void sortLines(bool descending);
    Q_INVOKABLE void removeDuplicates();

    Q_INVOKABLE void toggleMark(qint64 line);
    Q_INVOKABLE void markAllMatches();
    Q_INVOKABLE void clearMarks();
    Q_INVOKABLE void copyMarked();
    Q_INVOKABLE void cutMarked();

    Q_INVOKABLE void find(const QString &text, bool caseSensitive, bool wholeWord);
    Q_INVOKABLE void clearFind();
    Q_INVOKABLE qint64 matchNumber(int index) const;
    Q_INVOKABLE QString matchText(int index) const;
    Q_INVOKABLE QString lineText(qint64 line) const;
    Q_INVOKABLE void copyText(const QString &text);

signals:
    void fileChanged();
    void marksChanged();
    void busyChanged();
    void progressChanged();
    void statusChanged();
    void errorChanged();
    void matchesChanged();
    void findingChanged();
    void findMatch(qint64 line, const QString &text);
    void findFinished();
    void requestGoToLine(qint64 line);

private:
    void reloadIndex(const QString &message, bool clearMarks);
    void setBusy(bool busy);
    void setStatus(const QString &status);
    void setError(const QString &error);
    void postProgress(double fraction, const QString &text);

    TextModel *m_model = nullptr;
    PortalFilePicker *m_picker = nullptr;

    QString m_path;
    bool m_busy = false;
    bool m_finding = false;
    qreal m_progress = 0;
    QString m_progressText;
    QString m_status;
    QString m_error;

    QAtomicInt m_cancel{0};
    QAtomicInt m_lastProgress{0};

    QVector<QPair<qint64, QString>> m_matches;
    QVector<qint64> m_matchLines;
    qint64 m_totalMatches = 0;
    bool m_matchesTruncated = false;
};
