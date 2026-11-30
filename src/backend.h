#pragma once

#include <QAtomicInt>
#include <QObject>
#include <QVariantList>
#include <QVariantMap>
#include <QVector>

#include <functional>
#include <memory>

class LineIndex;
class QQuickTextDocument;
class QTextDocument;
class SyntaxHighlighter;
class PortalFilePicker;
class TextModel;
class QTimer;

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

    // The editor: files small enough to hold in memory open as editable text;
    // anything larger, or binary, opens in the read-only large-file view.
    Q_PROPERTY(bool editMode READ editMode NOTIFY fileChanged)
    Q_PROPERTY(bool untitled READ untitled NOTIFY fileChanged)
    Q_PROPERTY(QString language READ language NOTIFY languageChanged)
    Q_PROPERTY(QString languageName READ languageName NOTIFY languageChanged)
    Q_PROPERTY(QString lineComment READ lineComment NOTIFY languageChanged)
    Q_PROPERTY(QVariantList languages READ languages CONSTANT)
    Q_PROPERTY(QString lineEnding READ lineEnding NOTIFY fileChanged)
    Q_PROPERTY(QString encoding READ encoding NOTIFY fileChanged)
    Q_PROPERTY(QString fileFolderUrl READ fileFolderUrl NOTIFY fileChanged)

    // Tabs: each Backend is one tab and owns the text document the editor shows while it is current
    // (its own undo history, bookmarks and unsaved state).
    Q_PROPERTY(bool modified READ modified NOTIFY modifiedChanged)
    // Save by itself a second after the last edit (Tabs sets it for every tab).
    Q_PROPERTY(bool autoSave READ autoSave WRITE setAutoSave NOTIFY autoSaveChanged)
    Q_PROPERTY(QVariantMap viewState READ viewState WRITE setViewState NOTIFY viewStateChanged)
    Q_PROPERTY(QObject *highlighter READ highlighter CONSTANT)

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

    bool editMode() const { return m_editMode; }
    bool untitled() const { return m_editMode && m_path.isEmpty(); }
    QString language() const { return m_language; }
    QString languageName() const;
    QString lineComment() const;
    QVariantList languages() const;
    QString lineEnding() const { return m_crlf ? QStringLiteral("CRLF") : QStringLiteral("LF"); }
    QString encoding() const { return m_latin1 ? QStringLiteral("Latin-1") : QStringLiteral("UTF-8"); }
    QString fileFolderUrl() const;

    QTextDocument *document() const { return m_document; }
    QObject *highlighter() const;
    SyntaxHighlighter *syntaxHighlighter() const { return m_highlighter; }
    bool modified() const;
    // An untitled, empty, unchanged tab: the next opened file replaces it instead of adding a tab.
    bool isBlank() const;
    QVariantMap viewState() const { return m_viewState; }
    void setViewState(const QVariantMap &state);
    // After a save, or when unsaved changes are discarded.
    Q_INVOKABLE void markSaved();

    // Files up to this size open in the editor.
    static constexpr qint64 kEditLimit = 8LL << 20;

    // forceView opens even a small file in the read-only large-file view.
    Q_INVOKABLE void openFile(const QString &path, bool forceView = false);
    Q_INVOKABLE void openWithPicker();
    Q_INVOKABLE void openExternally();
    Q_INVOKABLE void cancel();

    // 0 A→Z, 1 Z→A, 2 shortest first, 3 longest first (large-file view).
    Q_INVOKABLE void sortLines(int order);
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
    Q_INVOKABLE void copyLine(qint64 line);

    Q_INVOKABLE void newDocument();
    // The text of the file just opened in the editor; hands it over once.
    Q_INVOKABLE QString takeEditorText();
    // Saves to the current file. False when there is none yet (use saveAs).
    Q_INVOKABLE bool saveText(const QString &text);
    Q_INVOKABLE bool saveTextTo(const QString &path, const QString &text);
    // Opens the desktop's save dialog; saveAsChosen(path) follows.
    Q_INVOKABLE void saveAs();
    Q_INVOKABLE void setLanguage(const QString &language);
    // Renames the file on disk (same folder) and keeps the tab on it. False, with the reason in
    // error(), when the name is empty or has a '/', a file of that name exists, the tab has no file
    // yet (use saveAs), the tab is busy, or the rename fails.
    Q_INVOKABLE bool renameFile(const QString &newName);
    // Saves the editor's text now if it has unsaved changes. A tab with no file yet gets one from
    // the new-file provider (an empty one is left alone). True when nothing is left unsaved.
    Q_INVOKABLE bool saveNow();
    bool autoSave() const { return m_autoSave; }
    void setAutoSave(bool on);
    // Where an untitled tab's text goes when it saves by itself (Tabs: a free name in the folder).
    void setNewFilePathProvider(std::function<QString()> provider) { m_newFilePath = std::move(provider); }
    void showError(const QString &message) { setError(message); }
    // LineTools::Operation on text; the editor applies the result as one undo step.
    Q_INVOKABLE QString transformLines(const QString &text, int operation) const;
    Q_INVOKABLE QString markdownHtml(const QString &text, const QVariantMap &style) const;
    Q_INVOKABLE void setStatusText(const QString &text) { setStatus(text); }
    // Replaces [start, end) of the editor's document as one undo step, so a
    // sort, a "replace all" or a comment toggle is undone with one Ctrl+Z.
    Q_INVOKABLE void replaceText(QQuickTextDocument *document, int start, int end, const QString &text);
    // Plain-text clipboard for the editor (fast on any size).
    Q_INVOKABLE void copyRange(QQuickTextDocument *document, int start, int end);
    Q_INVOKABLE QString clipboardText() const;
    // Every match of text in the document (character positions), at most limit of them.
    Q_INVOKABLE QList<int> findInDocument(QQuickTextDocument *document, const QString &text, bool caseSensitive,
                                          bool wholeWord, int limit) const;

    // Editor bookmarks (src/bookmarks.h). Lines are 0-based.
    Q_INVOKABLE bool toggleBookmark(QQuickTextDocument *document, int line);
    Q_INVOKABLE int bookmarkMatches(QQuickTextDocument *document, const QString &text, bool caseSensitive, bool wholeWord);
    Q_INVOKABLE void clearBookmarks(QQuickTextDocument *document);
    Q_INVOKABLE int bookmarkCount(QQuickTextDocument *document) const;
    Q_INVOKABLE int removeBookmarkedLines(QQuickTextDocument *document, bool removeMarked);
    Q_INVOKABLE int copyBookmarkedLines(QQuickTextDocument *document);
    // Copies the bookmarked lines to the clipboard, then removes them (one Ctrl+Z brings them back).
    Q_INVOKABLE int cutBookmarkedLines(QQuickTextDocument *document);
    // Character span [start, end) covering lines from..to (1-based, either order, end includes the
    // last line's newline when there is one). Empty list when a number is outside 1..line count.
    Q_INVOKABLE QVariantList lineRangeSpan(QQuickTextDocument *document, int from, int to) const;
    Q_INVOKABLE int nextBookmark(QQuickTextDocument *document, int line, bool forward) const;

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
    void languageChanged();
    void editorTextReady();
    void saveAsChosen(const QString &path);
    void saveAsUnavailable(const QString &suggestedPath);
    void saved();
    void modifiedChanged();
    void viewStateChanged();
    // The file picker chose a file; the tabs open it (in a new tab when this one is in use).
    void fileChosen(const QString &path);
    void autoSaveChanged();

private:
    void reloadIndex(const QString &message, bool clearMarks);
    void setBusy(bool busy);
    void setStatus(const QString &status);
    void setError(const QString &error);
    void postProgress(double fraction, const QString &text);
    bool loadIntoEditor(const QString &path);
    void closeLargeFile();

    TextModel *m_model = nullptr;
    QTextDocument *m_document = nullptr;
    SyntaxHighlighter *m_highlighter = nullptr;
    QVariantMap m_viewState;
    PortalFilePicker *m_picker = nullptr;

    QString m_path;
    bool m_autoSave = false;
    QTimer *m_autoSaveTimer = nullptr;
    std::function<QString()> m_newFilePath;
    bool m_editMode = true;
    QString m_editorText;
    QString m_language = QStringLiteral("plain");
    bool m_crlf = false;
    bool m_latin1 = false;
    bool m_bom = false;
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
