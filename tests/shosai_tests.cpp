#include <QDir>
#include <QFile>
#include <QTemporaryDir>
#include <QSignalSpy>
#include <QtTest>

#include <QClipboard>
#include <QElapsedTimer>
#include <QFontDatabase>
#include <functional>
#include <QGuiApplication>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQuickItem>
#include <QQuickStyle>
#include <QQuickTextDocument>
#include <QQuickWindow>
#include <QStyleHints>
#include <QTextCursor>
#include <QTextDocument>
#include <QtQml>

#include "backend.h"
#include "bookmarks.h"
#include "fileops.h"
#include "lineindex.h"
#include "linenumbers.h"
#include "linetools.h"
#include "markdownrenderer.h"
#include "markdownview.h"
#include "singleinstance.h"
#include "syntaxhighlighter.h"
#include "tabs.h"
#include "textmodel.h"
#include "theme.h"

class ShosaiTests : public QObject
{
    Q_OBJECT

private slots:
    void indexCountsLines()
    {
        QTemporaryDir dir;
        const QString path = write(dir, "a\nb\nc\n");

        LineIndex index;
        QVERIFY(index.build(path, nullptr));
        QCOMPARE(index.lineCount(), qint64(3));
        QCOMPARE(index.line(0), QString("a"));
        QCOMPARE(index.line(2), QString("c"));
        QVERIFY(!index.hasLine(3));
    }

    void indexKeepsALastLineWithoutNewline()
    {
        QTemporaryDir dir;
        const QString path = write(dir, "one\ntwo");

        LineIndex index;
        QVERIFY(index.build(path, nullptr));
        QCOMPARE(index.lineCount(), qint64(2));
        QCOMPARE(index.line(1), QString("two"));
    }

    void indexStripsCarriageReturns()
    {
        QTemporaryDir dir;
        const QString path = write(dir, "alpha\r\nbeta\r\n");

        LineIndex index;
        QVERIFY(index.build(path, nullptr));
        QCOMPARE(index.lineCount(), qint64(2));
        QCOMPARE(index.line(0), QString("alpha"));
        QCOMPARE(index.rawLine(1), QByteArray("beta"));
    }

    void indexReadsAcrossBlocks()
    {
        QTemporaryDir dir;
        QByteArray contents;
        const int lines = 120000;
        for (int i = 0; i < lines; ++i)
            contents += QByteArray::number(i) + " padding padding padding\n";
        const QString path = write(dir, contents);

        LineIndex index;
        QVERIFY(index.build(path, nullptr));
        QCOMPARE(index.lineCount(), qint64(lines));
        QVERIFY(index.blocks().size() > 1);
        QCOMPARE(index.line(0), QString("0 padding padding padding"));
        QCOMPARE(index.line(lines - 1), QString::number(lines - 1) + " padding padding padding");
        QCOMPARE(index.line(60000), QString("60000 padding padding padding"));
    }

    void indexCanBeCancelled()
    {
        QTemporaryDir dir;
        const QString path = write(dir, "a\nb\nc\nd\n");

        LineIndex index;
        const bool built = index.build(path, [](qint64, qint64) { return false; });
        QVERIFY(!built);
        QVERIFY(!index.isOpen());
    }

    void sortsAscendingAndDescending()
    {
        QTemporaryDir dir;
        const QString path = write(dir, "banana\napple\ncherry\napple\n");

        auto result = FileOps::sortFile(path, false, nullptr, nullptr);
        QVERIFY2(result.ok, qPrintable(result.error));
        QCOMPARE(read(path), QByteArray("apple\napple\nbanana\ncherry\n"));

        result = FileOps::sortFile(path, true, nullptr, nullptr);
        QVERIFY2(result.ok, qPrintable(result.error));
        QCOMPARE(read(path), QByteArray("cherry\nbanana\napple\napple\n"));
    }

    void sortKeepsALastLineWithoutNewline()
    {
        QTemporaryDir dir;
        const QString path = write(dir, "b\na\nc");

        const auto result = FileOps::sortFile(path, false, nullptr, nullptr);
        QVERIFY2(result.ok, qPrintable(result.error));
        QCOMPARE(read(path), QByteArray("a\nb\nc\n"));
    }

    void sortKeepsTheOriginalAsBackup()
    {
        QTemporaryDir dir;
        const QString path = write(dir, "b\na\n");

        QVERIFY(FileOps::sortFile(path, false, nullptr, nullptr).ok);
        QCOMPARE(read(path + ".bak"), QByteArray("b\na\n"));
    }

    void removesDuplicates()
    {
        QTemporaryDir dir;
        const QString path = write(dir, "b\na\nc\na\nb\nb\n");

        const auto result = FileOps::dedupeFile(path, nullptr, nullptr);
        QVERIFY2(result.ok, qPrintable(result.error));
        QCOMPARE(read(path), QByteArray("a\nb\nc\n"));
        QCOMPARE(result.linesIn - result.linesOut, qint64(3));
    }

    void extractsMarkedLines()
    {
        QTemporaryDir dir;
        const QString path = write(dir, "zero\none\ntwo\nthree\n");
        const QString output = dir.filePath("marked.txt");

        const auto result = FileOps::extractLines(path, {3, 1}, output, nullptr, nullptr);
        QVERIFY2(result.ok, qPrintable(result.error));
        QCOMPARE(read(output), QByteArray("one\nthree\n"));
        QCOMPARE(read(path), QByteArray("zero\none\ntwo\nthree\n"));
    }

    void removesMarkedLines()
    {
        QTemporaryDir dir;
        const QString path = write(dir, "zero\none\ntwo\nthree\n");

        const auto result = FileOps::removeLines(path, {1, 3}, nullptr, nullptr);
        QVERIFY2(result.ok, qPrintable(result.error));
        QCOMPARE(read(path), QByteArray("zero\ntwo\n"));
        QCOMPARE(read(path + ".bak"), QByteArray("zero\none\ntwo\nthree\n"));
    }

    void numbersAreGroupedWithCommas()
    {
        QCOMPARE(TextModel::formatNumber(999), QString("999"));
        QCOMPARE(TextModel::formatNumber(1000), QString("1,000"));
        QCOMPARE(TextModel::formatNumber(1234567), QString("1,234,567"));
    }

    void themeFallsBackWithoutOmarchy()
    {
        QTemporaryDir dir;
        Theme theme(dir.path());
        QCOMPARE(theme.accent(), QString("#FFD60A"));
        QCOMPARE(theme.accentForeground(), QString("black"));
    }

    void themeReadsEveryColour()
    {
        QTemporaryDir dir;
        QDir(dir.path()).mkpath("theme");
        QFile colors(dir.path() + "/theme/colors.toml");
        QVERIFY(colors.open(QIODevice::WriteOnly));
        colors.write("mode = \"dark\"\n"
                     "accent = \"#8bc9eb\"\n"
                     "background = \"#16242d\"\n"
                     "foreground = \"#d6e2ee\"\n"
                     "selection = \"#243d56\"\n");
        colors.close();

        Theme theme(dir.path());
        QCOMPARE(theme.accent(), QString("#8bc9eb"));
        QCOMPARE(theme.background(), QString("#16242d"));
        QCOMPARE(theme.foreground(), QString("#d6e2ee"));
        QCOMPARE(theme.selection(), QString("#243d56"));
        QCOMPARE(theme.accentForeground(), QString("black"));
    }

    void backendFindsEveryMatchingLine()
    {
        QTemporaryDir dir;
        const QString path = write(dir, "apple\nbanana\napple pie\ncherry\n");

        Backend backend;
        backend.openFile(path, true);
        QTRY_VERIFY_WITH_TIMEOUT(backend.hasFile(), 5000);

        QSignalSpy finished(&backend, &Backend::findFinished);
        backend.find("apple", true, false);
        QVERIFY(finished.wait(5000));
        QCOMPARE(backend.totalMatches(), qint64(2));
        QCOMPARE(backend.matchCount(), 2);
        QCOMPARE(backend.matchNumber(0), qint64(1));
        QCOMPARE(backend.matchNumber(1), qint64(3));

        backend.markAllMatches();
        QCOMPARE(backend.markCount(), 2);

        backend.clearMarks();
        QCOMPARE(backend.markCount(), 0);
    }

    void backendHonoursCaseAndWholeWord()
    {
        QTemporaryDir dir;
        const QString path = write(dir, "Apple\napple pie\nappleseed\n");

        Backend backend;
        backend.openFile(path, true);
        QTRY_VERIFY_WITH_TIMEOUT(backend.hasFile(), 5000);

        QSignalSpy finished(&backend, &Backend::findFinished);
        backend.find("APPLE", false, false);
        QVERIFY(finished.wait(5000));
        QCOMPARE(backend.totalMatches(), qint64(3));

        finished.clear();
        backend.find("apple", false, true);
        QVERIFY(finished.wait(5000));
        QCOMPARE(backend.totalMatches(), qint64(2));
    }

    void backendCopiesMarkedLines()
    {
        QTemporaryDir dir;
        const QString path = write(dir, "zero\none\ntwo\nthree\n");

        Backend backend;
        backend.openFile(path, true);
        QTRY_VERIFY_WITH_TIMEOUT(backend.hasFile(), 5000);

        backend.toggleMark(1);
        backend.toggleMark(3);
        QCOMPARE(backend.markCount(), 2);

        backend.copyMarked();
        QTRY_VERIFY_WITH_TIMEOUT(QFile::exists(path + ".marked.txt"), 5000);
        QCOMPARE(read(path + ".marked.txt"), QByteArray("one\nthree\n"));
        QCOMPARE(read(path), QByteArray("zero\none\ntwo\nthree\n"));
    }


    // ───────── line tools ─────────

    void sortsByLengthBothWays()
    {
        const QString text = "135468\n1\n11235\n112\n";
        QCOMPARE(LineTools::transform(text, LineTools::ShortestFirst), QString("1\n112\n11235\n135468\n"));
        QCOMPARE(LineTools::transform(text, LineTools::LongestFirst), QString("135468\n11235\n112\n1\n"));
    }

    void lengthSortKeepsTiesInOrder()
    {
        QCOMPARE(LineTools::transform("bb\naa\nc\ndd", LineTools::ShortestFirst), QString("c\nbb\naa\ndd"));
        QCOMPARE(LineTools::transform("bb\naa\nccc", LineTools::LongestFirst), QString("ccc\nbb\naa"));
    }

    void lengthCountsCharactersNotBytes()
    {
        // "é" is one character, two UTF-8 bytes; "😀" is one character, two UTF-16 units.
        QCOMPARE(LineTools::visibleLength(QString::fromUtf8("é😀")), 2);
        QCOMPARE(LineTools::transform(QString::fromUtf8("abc\né😀"), LineTools::ShortestFirst),
                 QString::fromUtf8("é😀\nabc"));
    }

    void sortsNaturallyAndRemovesDuplicatesInPlace()
    {
        QCOMPARE(LineTools::transform("file10\nfile2\nFile1", LineTools::SortAscending), QString("File1\nfile2\nfile10"));
        QCOMPARE(LineTools::transform("a\nc\nb", LineTools::SortDescending), QString("c\nb\na"));
        QCOMPARE(LineTools::transform("b\na\nb\nc\na\n", LineTools::RemoveDuplicates), QString("b\na\nc\n"));
        QCOMPARE(LineTools::transform("1\n2\n3", LineTools::Reverse), QString("3\n2\n1"));
    }

    void largeFileSortsByLength()
    {
        QTemporaryDir dir;
        const QString path = write(dir, "135468\n1\nbb\n11235\naa\n112\n");

        auto result = FileOps::sortFile(path, FileOps::SortOrder::ShortestFirst, nullptr, nullptr);
        QVERIFY2(result.ok, qPrintable(result.error));
        QCOMPARE(read(path), QByteArray("1\nbb\naa\n112\n11235\n135468\n"));

        result = FileOps::sortFile(path, FileOps::SortOrder::LongestFirst, nullptr, nullptr);
        QVERIFY2(result.ok, qPrintable(result.error));
        QCOMPARE(read(path), QByteArray("135468\n11235\n112\nbb\naa\n1\n"));
        QCOMPARE(FileOps::utf8Length(QByteArray("\xC3\xA9x")), qint64(2));
    }

    // ───────── languages and markdown ─────────

    void detectsLanguages()
    {
        QCOMPARE(SyntaxHighlighter::languageFor("script.py"), QString("python"));
        QCOMPARE(SyntaxHighlighter::languageFor("README.md"), QString("markdown"));
        QCOMPARE(SyntaxHighlighter::languageFor("Makefile"), QString("makefile"));
        QCOMPARE(SyntaxHighlighter::languageFor("main.rs"), QString("rust"));
        QCOMPARE(SyntaxHighlighter::languageFor("deploy", "#!/usr/bin/env bash"), QString("shell"));
        QCOMPARE(SyntaxHighlighter::languageFor("tool", "#!/usr/bin/python3"), QString("python"));
        QCOMPARE(SyntaxHighlighter::languageFor("notes.txt"), QString("plain"));
    }

    void highlightsPythonTokens()
    {
        QTextDocument doc;
        doc.setPlainText("def f():\n    return \"hi\"  # done\n");
        SyntaxHighlighter highlighter;
        highlighter.setLanguage("python");
        highlighter.setDocument(&doc);
        highlighter.rehighlight();

        const auto formatAt = [&](int block, int column) {
            const QTextBlock b = doc.findBlockByNumber(block);
            for (const QTextLayout::FormatRange &range : b.layout()->formats())
                if (column >= range.start && column < range.start + range.length)
                    return range.format;
            return QTextCharFormat();
        };
        const QColor keyword = formatAt(0, 0).foreground().color();
        const QColor function = formatAt(0, 4).foreground().color();
        const QColor string = formatAt(1, 12).foreground().color();
        const QColor comment = formatAt(1, 18).foreground().color();
        QVERIFY(keyword.isValid() && function.isValid() && string.isValid() && comment.isValid());
        QVERIFY(keyword != function);
        QVERIFY(string != comment);
        QVERIFY(formatAt(1, 18).fontItalic());
    }

    void rendersMarkdownStructure()
    {
        const QString html = MarkdownRenderer::toHtml("# Title\n\nSome **bold** text.\n\n```\ncode\n```\n",
                                                      {{"fontSize", 15}, {"accent", "#ff0000"}});
        QVERIFY(html.contains("Title"));
        QVERIFY(html.contains("font-size:30px"));
        QVERIFY(html.contains("#ff0000"));
        QVERIFY(html.contains("code"));
        QVERIFY(!html.contains("padding-left:16;")); // padding gets its unit back
    }

    // ───────── editor backend ─────────

    void smallFilesOpenInTheEditor()
    {
        QTemporaryDir dir;
        const QString path = write(dir, "hello\r\nworld\r\n");

        Backend backend;
        QSignalSpy ready(&backend, &Backend::editorTextReady);
        backend.openFile(path);
        QCOMPARE(ready.count(), 1);
        QVERIFY(backend.editMode());
        QVERIFY(!backend.hasFile());
        QCOMPARE(backend.lineEnding(), QString("CRLF"));
        QCOMPARE(backend.takeEditorText(), QString("hello\nworld\n"));

        // Line endings come back as they were.
        QVERIFY(backend.saveText("hello\nthere\n"));
        QCOMPARE(read(path), QByteArray("hello\r\nthere\r\n"));
    }

    void savingKeepsTheByteOrderMarkAndLatin1()
    {
        QTemporaryDir dir;
        const QString bom = write(dir, "\xEF\xBB\xBFtext\n");
        Backend backend;
        backend.openFile(bom);
        QCOMPARE(backend.takeEditorText(), QString("text\n"));
        QVERIFY(backend.saveText("changed\n"));
        QCOMPARE(read(bom), QByteArray("\xEF\xBB\xBF" "changed\n"));

        const QString latin = write(dir, "caf\xE9\n");
        backend.openFile(latin);
        QCOMPARE(backend.encoding(), QString("Latin-1"));
        QCOMPARE(backend.takeEditorText(), QString::fromUtf8("café\n"));
        QVERIFY(backend.saveText(QString::fromUtf8("café!\n")));
        QCOMPARE(read(latin), QByteArray("caf\xE9!\n"));
    }

    void untitledNeedsSaveAs()
    {
        QTemporaryDir dir;
        Backend backend;
        backend.newDocument();
        QVERIFY(backend.untitled());
        QVERIFY(!backend.saveText("x"));
        const QString path = dir.filePath("new.py");
        QVERIFY(backend.saveTextTo(path, "print(1)\n"));
        QCOMPARE(read(path), QByteArray("print(1)\n"));
        QCOMPARE(backend.language(), QString("python"));
        QVERIFY(!backend.untitled());
    }

    void binaryFilesOpenInTheLargeView()
    {
        QTemporaryDir dir;
        const QString path = write(dir, QByteArray("abc\0def\n", 8));
        Backend backend;
        backend.openFile(path);
        QVERIFY(!backend.editMode());
        QTRY_VERIFY_WITH_TIMEOUT(backend.hasFile(), 5000);
    }

    void largeViewSortsByLength()
    {
        QTemporaryDir dir;
        const QString path = write(dir, "135468\n1\n11235\n112\n");
        Backend backend;
        backend.openFile(path, true);
        QTRY_VERIFY_WITH_TIMEOUT(backend.hasFile() && !backend.busy(), 5000);
        backend.sortLines(2);
        QTRY_VERIFY_WITH_TIMEOUT(!backend.busy() && read(path) == QByteArray("1\n112\n11235\n135468\n"), 5000);
    }


    // ───────── bookmarks ─────────

    void bookmarksMatchToggleAndRemove()
    {
        QTextDocument doc;
        doc.setPlainText("a@yahoo.com\nb@gmail.com\nc@Yahoo!.fr\nd@gmail.com\n");
        QCOMPARE(Bookmarks::markMatching(&doc, "yahoo", false, false), 2);
        QCOMPARE(Bookmarks::count(&doc), 2);
        QCOMPARE(doc.toPlainText(), QString("a@yahoo.com\nb@gmail.com\nc@Yahoo!.fr\nd@gmail.com\n")); // text untouched
        QCOMPARE(Bookmarks::markMatching(&doc, "yahoo", false, false), 0);                             // no doubles
        QCOMPARE(Bookmarks::next(&doc, 0, true), 2);
        QCOMPARE(Bookmarks::next(&doc, 2, true), 0);                                                  // wraps
        QCOMPARE(Bookmarks::linesText(&doc, true), QString("a@yahoo.com\nc@Yahoo!.fr"));

        QVERIFY(Bookmarks::toggle(&doc, 1));  // on
        QVERIFY(!Bookmarks::toggle(&doc, 1)); // off again
        QCOMPARE(Bookmarks::count(&doc), 2);

        QCOMPARE(Bookmarks::removeLines(&doc, true), 2);
        QCOMPARE(doc.toPlainText(), QString("b@gmail.com\nd@gmail.com\n"));
        doc.undo();
        QCOMPARE(doc.toPlainText(), QString("a@yahoo.com\nb@gmail.com\nc@Yahoo!.fr\nd@gmail.com\n"));
    }

    void bookmarksKeepOnlyAndCaseAndWholeWord()
    {
        QTextDocument doc;
        doc.setPlainText("Yahoo! mail\nyahoo\nyahoos\nother");
        QCOMPARE(Bookmarks::markMatching(&doc, "Yahoo", true, false), 1);  // case-sensitive
        Bookmarks::clear(&doc);
        QCOMPARE(Bookmarks::markMatching(&doc, "yahoo", false, true), 2);  // whole word: not "yahoos"
        QCOMPARE(Bookmarks::removeLines(&doc, false), 2);                  // keep only bookmarked
        QCOMPARE(doc.toPlainText(), QString("Yahoo! mail\nyahoo"));
    }

    // ───────── the window, driven by the keyboard ─────────

    void backendCutsBookmarkedLinesAndSpansRanges()
    {
        QTextDocument doc("one\ntwo\nthree\nfour");
        QQuickTextDocument *none = nullptr;
        QCOMPARE(Backend().lineRangeSpan(none, 1, 2), QVariantList());

        // lineRangeSpan and cutBookmarkedLines take the QML wrapper; test the same rules directly.
        Bookmarks::toggle(&doc, 1);
        Bookmarks::toggle(&doc, 3);
        QCOMPARE(Bookmarks::linesText(&doc, true), QString("two\nfour"));
        QCOMPARE(Bookmarks::removeLines(&doc, true), 2);
        QCOMPARE(doc.toPlainText(), QString("one\nthree"));
    }

    void renamesTheFileOnDisk()
    {
        QTemporaryDir dir;
        const QString a = write(dir, "a\n");
        const QString taken = write(dir, "keep\n");
        Backend backend;
        backend.openFile(a);
        QTRY_VERIFY(!backend.filePath().isEmpty() && !backend.busy());
        QVERIFY(backend.renameFile("script.py"));
        QVERIFY(!QFile::exists(a));
        QCOMPARE(read(dir.filePath("script.py")), QByteArray("a\n"));
        QCOMPARE(backend.fileName(), QString("script.py"));
        QCOMPARE(backend.language(), QString("python"));          // follows the new extension
        QVERIFY(backend.renameFile("script.py"));                  // same name: nothing to do
        QVERIFY(!backend.renameFile(QFileInfo(taken).fileName())); // never replaces a file
        QCOMPARE(read(taken), QByteArray("keep\n"));
        QVERIFY(!backend.error().isEmpty());
        QVERIFY(!backend.renameFile("sub/x.txt"));                 // stays in its folder
        QVERIFY(!backend.renameFile("  "));
        QVERIFY(QFile::exists(dir.filePath("script.py")));
        Backend untitled;
        untitled.newDocument();
        QVERIFY(!untitled.renameFile("x.txt"));                    // no file yet: Save as
    }

    void autoSavesAfterAnEdit()
    {
        QTemporaryDir dir;
        const QString a = write(dir, "one\n");
        Backend backend;
        backend.openFile(a);
        QTRY_VERIFY(!backend.busy() && !backend.filePath().isEmpty());
        backend.document()->setPlainText(backend.takeEditorText());
        backend.markSaved();
        backend.setAutoSave(true);
        QTextCursor cursor(backend.document());
        cursor.movePosition(QTextCursor::End);
        cursor.insertText("two\n");
        QVERIFY(backend.modified());
        QCOMPARE(read(a), QByteArray("one\n"));                    // not on every key
        QTRY_COMPARE_WITH_TIMEOUT(read(a), QByteArray("one\ntwo\n"), 4000);
        QVERIFY(!backend.modified());

        // A new tab's text gets a file from the provider; an empty one never makes a file.
        Backend untitled;
        untitled.newDocument();
        const QString target = dir.filePath("New text file.txt");
        untitled.setNewFilePathProvider([&] { return target; });
        QVERIFY(untitled.saveNow());
        QVERIFY(!QFile::exists(target));
        QTextCursor(untitled.document()).insertText("hi");
        QVERIFY(untitled.saveNow());
        QCOMPARE(read(target), QByteArray("hi"));
        QCOMPARE(untitled.filePath(), QFileInfo(target).absoluteFilePath());
        QVERIFY(!untitled.modified());
    }

    void newFilesGoInTheOpenFilesFolder()
    {
        QTemporaryDir dir, other;
        QDir(dir.path()).mkdir("sub");
        const QString inSub = dir.filePath("sub/notes.txt");
        { QFile f(inSub); QVERIFY(f.open(QIODevice::WriteOnly)); f.write("x\n"); }
        Tabs tabs;
        tabs.setDefaultFolder(other.path());
        QCOMPARE(tabs.newFileFolder(), other.path());              // nothing open: the default folder
        tabs.openPaths({inSub});
        QCOMPARE(tabs.newFileFolder(), dir.filePath("sub"));
        tabs.newFile();
        QVERIFY(QFile::exists(dir.filePath("sub/New text file.txt")));
        QCOMPARE(tabs.count(), 2);
        tabs.newFile();                                            // the new file's folder is the same one
        QVERIFY(QFile::exists(dir.filePath("sub/New text file 2.txt")));
        QCOMPARE(Tabs::freeNewFilePath(dir.filePath("sub")), dir.filePath("sub/New text file 3.txt"));
        QCOMPARE(read(inSub), QByteArray("x\n"));                 // nothing else touched
    }

    void tabsOpenReuseAndClose()
    {
        QTemporaryDir dir;
        const QString a = write(dir, "a\n");
        Tabs tabs;
        QCOMPARE(tabs.count(), 1);
        QVERIFY(tabs.currentBackend()->isBlank());
        tabs.openPaths({a});
        QCOMPARE(tabs.count(), 1);                              // the blank tab was reused
        QCOMPARE(tabs.indexOfPath(a), 0);
        tabs.openPaths({dir.filePath("missing.txt")});          // no tab for a file that is not there
        QCOMPARE(tabs.count(), 1);
        QVERIFY(!tabs.currentBackend()->error().isEmpty());
        tabs.newTab();
        QCOMPARE(tabs.count(), 2);
        QCOMPARE(tabs.currentIndex(), 1);
        tabs.closeTab(1);
        QCOMPARE(tabs.count(), 1);
        QCOMPARE(tabs.currentIndex(), 0);
        tabs.closeTab(0);                                       // never zero tabs
        QCOMPARE(tabs.count(), 1);
        QVERIFY(tabs.currentBackend()->isBlank());
    }

    void forwardsFilesToTheWindowOnThisWorkspace()
    {
        QTemporaryDir dir;
        SingleInstance server;
        server.setServerPidForTest(4242001);
        QVERIFY(server.listen());
        QSignalSpy spy(&server, &SingleInstance::openRequested);
        // The client blocks while it waits for the reply, so it runs on another thread.
        bool forwarded = false;
        QThread *thread = QThread::create([&] {
            SingleInstance client;
            client.setServerPidForTest(4242001);
            forwarded = client.forward({dir.filePath("x.txt")});
        });
        thread->start();
        QTRY_VERIFY(thread->isFinished());
        delete thread;
        QVERIFY(forwarded);
        QCOMPARE(spy.count(), 1);
        QCOMPARE(spy.at(0).at(0).toStringList(), QStringList{dir.filePath("x.txt")});
    }

    void windowEditsSortsFindsAndSaves()
    {
        QTemporaryDir dir;
        const QString path = write(dir, "135468\n1\n11235\n112");

        QQuickStyle::setStyle("Material");
        QFontDatabase::addApplicationFont(QStringLiteral(":/fonts/Anybody.ttf"));
        QFontDatabase::addApplicationFont(QStringLiteral(":/fonts/AzeretMono.ttf"));
        qmlRegisterType<SyntaxHighlighter>("Shosai", 1, 0, "SyntaxHighlighter");
        qmlRegisterType<LineNumbers>("Shosai", 1, 0, "LineNumbers");
        qmlRegisterType<MarkdownView>("Shosai", 1, 0, "MarkdownView");
        QCoreApplication::setOrganizationName("shosai-tests");

        QTemporaryDir themeDir;
        Theme theme(themeDir.path());
        Tabs tabs;
        Backend &backend = *tabs.currentBackend(); // the first tab; this test stays in it until the tab part
        QQmlApplicationEngine engine;
        engine.rootContext()->setContextProperty("theme", &theme);
        engine.rootContext()->setContextProperty("tabs", &tabs);
        tabs.setDefaultFolder(dir.path());
        engine.load(QUrl("qrc:/Main.qml"));
        QVERIFY(!engine.rootObjects().isEmpty());
        auto *window = qobject_cast<QQuickWindow *>(engine.rootObjects().constFirst());
        QVERIFY(window);
        // The scripted edits below check unsaved states: autosave is off until its own part.
        auto *prefs = window->findChild<QObject *>("prefs");
        QVERIFY(prefs);
        prefs->setProperty("autoSave", false);
        QVERIFY(!tabs.autoSave());
        window->requestActivate();
        QVERIFY(QTest::qWaitForWindowActive(window));

        // One editor per tab: always ask the window for the current one.
        auto editorNow = [window] { return window->property("editor").value<QQuickItem *>(); };
        QVERIFY(editorNow());
        auto text = [&] { return editorNow()->property("text").toString(); };

        // Removed on request: the overview rail, the header's transparency and "?" buttons; they
        // live in the Window menu now. Only the close button stays at the top right.
        QVERIFY(!window->findChild<QQuickItem *>("overviewRail"));
        QVERIFY(window->findChild<QObject *>("windowMenu"));

        // Header menus open when the pointer rests on a title, follow it to the next title, stay
        // open while it is on the menu, and close once it has left both.
        {
            prefs->setProperty("hoverMenus", true);
            auto *fileTitle = window->findChild<QQuickItem *>("menuTitleFile");
            auto *editTitle = window->findChild<QQuickItem *>("menuTitleEdit");
            auto *fileMenu = window->findChild<QObject *>("fileMenu");
            auto *editMenu = window->findChild<QObject *>("editMenu");
            QVERIFY(fileTitle && editTitle && fileMenu && editMenu);
            auto centre = [](QQuickItem *item) { return item->mapToScene(QPointF(item->width() / 2, item->height() / 2)).toPoint(); };
            QTest::mouseMove(window, QPoint(600, 400));
            QTest::mouseMove(window, centre(fileTitle));
            QTest::mouseMove(window, centre(fileTitle) + QPoint(3, 1));   // a hand never stops dead on arrival
            QTRY_VERIFY(fileMenu->property("visible").toBool());
            QVERIFY(editorNow()->hasActiveFocus());                    // typing still goes to the text
            QTest::qWait(300);                                       // open animation
            auto *menuItem = qobject_cast<QQuickItem *>(fileMenu->property("contentItem").value<QQuickItem *>());
            QVERIFY(menuItem);
            QTest::mouseMove(window, menuItem->mapToScene(QPointF(60, 20)).toPoint());   // onto "New"
            QTest::qWait(600);
            QVERIFY(fileMenu->property("visible").toBool());           // still open on its menu
            shot(window, "hover-menu");
            QTest::mouseMove(window, centre(fileTitle));
            QTest::mouseMove(window, centre(editTitle));
            QTest::mouseMove(window, centre(editTitle) + QPoint(3, 1));
            QTRY_VERIFY(editMenu->property("visible").toBool());
            QTRY_VERIFY(!fileMenu->property("visible").toBool());     // switched
            QTest::mouseMove(window, QPoint(600, 400));                // away
            QTRY_VERIFY_WITH_TIMEOUT(!editMenu->property("visible").toBool(), 2000);
            // Off: resting on a title opens nothing.
            prefs->setProperty("hoverMenus", false);
            QTest::mouseMove(window, centre(fileTitle));
            QTest::mouseMove(window, centre(fileTitle) + QPoint(3, 1));
            QTest::qWait(400);
            QVERIFY(!fileMenu->property("visible").toBool());
            QTest::mouseMove(window, QPoint(600, 400));
            prefs->setProperty("hoverMenus", true);
            editorNow()->forceActiveFocus();
        }

        // Typing into the untitled document.
        QTRY_VERIFY(editorNow()->hasActiveFocus());
        typeText(window, "hello");
        QCOMPARE(text(), QString("hello"));
        QVERIFY(window->property("dirty").toBool());

        // Quitting with unsaved changes asks first (here from the close button at the top right);
        // Esc cancels and keeps the text.
        auto *closeButton = window->findChild<QQuickItem *>("closeWindowButton");
        QVERIFY(closeButton);
        QTest::mouseClick(window, Qt::LeftButton, {}, closeButton->mapToScene(QPointF(16, 16)).toPoint());
        QVERIFY(window->property("unsavedOpen").toBool());
        QTest::keyClick(window, Qt::Key_Escape);
        QVERIFY(!window->property("unsavedOpen").toBool());
        QCOMPARE(text(), QString("hello"));

        // Open a real file (as if picked), which drops the untitled text.
        editorNow()->property("textDocument").value<QQuickTextDocument *>()->setModified(false);
        backend.openFile(path);
        QTRY_COMPARE(text(), QString("135468\n1\n11235\n112"));
        QVERIFY(!window->property("dirty").toBool());
        editorNow()->forceActiveFocus();

        // Sort by length, both ways, then undo in one step.
        QTest::keyClick(window, Qt::Key_L, Qt::ControlModifier | Qt::ShiftModifier);
        QCOMPARE(text(), QString("1\n112\n11235\n135468"));
        QTest::keyClick(window, Qt::Key_K, Qt::ControlModifier | Qt::ShiftModifier);
        QCOMPARE(text(), QString("135468\n11235\n112\n1"));
        QTest::keyClick(window, Qt::Key_Z, Qt::ControlModifier);
        QCOMPARE(text(), QString("1\n112\n11235\n135468"));

        // Select all, copy, go to the end, new line, paste.
        QTest::keyClick(window, Qt::Key_A, Qt::ControlModifier);
        QTest::keyClick(window, Qt::Key_C, Qt::ControlModifier);
        QCOMPARE(QGuiApplication::clipboard()->text(), QString("1\n112\n11235\n135468"));
        QTest::keyClick(window, Qt::Key_End, Qt::ControlModifier);
        QTest::keyClick(window, Qt::Key_Return);
        QTest::keyClick(window, Qt::Key_V, Qt::ControlModifier);
        QCOMPARE(text(), QString("1\n112\n11235\n135468\n1\n112\n11235\n135468"));

        // Find counts matches.
        QTest::keyClick(window, Qt::Key_F, Qt::ControlModifier);
        auto *findField = window->findChild<QQuickItem *>("findField");
        QVERIFY(findField);
        QTRY_VERIFY(findField->hasActiveFocus());
        typeText(window, "112");
        QTRY_COMPARE(window->property("matches").toList().size(), 4); // "112" twice, "11235" twice
        QTest::keyClick(window, Qt::Key_Escape);
        QVERIFY(!window->property("findOpen").toBool());

        // Remove duplicates, then save with Ctrl+S.
        QTest::keyClick(window, Qt::Key_D, Qt::ControlModifier | Qt::ShiftModifier);
        QCOMPARE(text(), QString("1\n112\n11235\n135468"));
        QTest::keyClick(window, Qt::Key_S, Qt::ControlModifier);
        QCOMPARE(read(path), QByteArray("1\n112\n11235\n135468"));
        QVERIFY(!window->property("dirty").toBool());

        // Tab indents; Enter keeps the indentation.
        QTest::keyClick(window, Qt::Key_End, Qt::ControlModifier);
        QTest::keyClick(window, Qt::Key_Return);
        QTest::keyClick(window, Qt::Key_Tab);
        typeText(window, "x");
        QTest::keyClick(window, Qt::Key_Return);
        typeText(window, "y");
        QVERIFY(text().endsWith("\n    x\n    y"));

        // Bookmark every line containing "Yahoo!", without changing the text, then remove them.
        {
            const QString mails = dir.filePath("mails.txt");
            QFile file(mails);
            QVERIFY(file.open(QIODevice::WriteOnly));
            file.write("ann@gmail.com\nbob@Yahoo!.com\ncat@gmail.com\ndan@yahoo!.fr\neve@outlook.com\n");
            file.close();
            editorNow()->property("textDocument").value<QQuickTextDocument *>()->setModified(false);
            backend.openFile(mails);
            const QString original("ann@gmail.com\nbob@Yahoo!.com\ncat@gmail.com\ndan@yahoo!.fr\neve@outlook.com\n");
            QTRY_COMPARE(text(), original);
            editorNow()->forceActiveFocus();

            QTest::keyClick(window, Qt::Key_F, Qt::ControlModifier);
            QTest::keyClick(window, Qt::Key_A, Qt::ControlModifier); // replace whatever was in the field
            typeText(window, "Yahoo!");
            QTRY_COMPARE(window->property("matches").toList().size(), 2);
            QTest::keyClick(window, Qt::Key_B, Qt::ControlModifier | Qt::ShiftModifier);
            QCOMPARE(window->property("bookmarkCount").toInt(), 2);
            {   // The status message never draws over the readouts, even in a narrow window full of bookmark buttons.
                const QSize was = window->size();
                window->resize(700, was.height());           // half a laptop screen
                QTRY_COMPARE(window->width(), 700);
                backend.setStatusText(QStringLiteral("No new lines contain \"gmail\" and this message is long"));
                QTest::qWait(50);
                shot(window, "status-narrow");
                auto *message = window->findChild<QQuickItem *>("statusMessage");
                auto *readout = window->findChild<QQuickItem *>("lnColStatus");
                QVERIFY(message && readout);
                const qreal messageRight = message->mapToScene(QPointF(message->width(), 0)).x();
                const qreal readoutLeft = readout->mapToScene(QPointF(0, 0)).x();
                QVERIFY2(messageRight <= readoutLeft + 0.5, qPrintable(QString("message ends at %1, Ln/Col starts at %2").arg(messageRight).arg(readoutLeft)));
                QVERIFY(readout->mapToScene(QPointF(0, 0)).x() >= 0);
                auto *encoding = window->findChild<QQuickItem *>("encodingStatus");
                QVERIFY(encoding);
                QVERIFY(encoding->mapToScene(QPointF(encoding->width(), 0)).x() <= window->width() + 0.5);
                // The bookmark actions sit on their own row, all on screen.
                auto *bar = window->findChild<QQuickItem *>("bookmarkBar");
                QVERIFY(bar && bar->isVisible());
                auto *cut = window->findChild<QQuickItem *>("cutBookmarkedButton");
                QVERIFY(cut);
                QVERIFY(cut->mapToScene(QPointF(cut->width(), 0)).x() <= window->width());
                QVERIFY(cut->mapToScene(QPointF(0, 0)).y() < encoding->mapToScene(QPointF(0, 0)).y());
                window->resize(was);
            }
            QCOMPARE(text(), original);                          // nothing replaced
            QVERIFY(!window->property("dirty").toBool());        // bookmarks are not edits

            QMetaObject::invokeMethod(window, "removeBookmarked", Q_ARG(QVariant, true));
            QCOMPARE(text(), QString("ann@gmail.com\ncat@gmail.com\neve@outlook.com\n"));
            QCOMPARE(window->property("bookmarkCount").toInt(), 0);
            QTest::keyClick(window, Qt::Key_Escape);             // close find, back to the editor
            QTest::keyClick(window, Qt::Key_Z, Qt::ControlModifier);
            QCOMPARE(text(), original);                          // one undo brings them back

            // Ctrl+B on the current line, F2 jumps to it, "keep only" leaves just that line.
            QTest::keyClick(window, Qt::Key_Home, Qt::ControlModifier);
            QTest::keyClick(window, Qt::Key_Down);
            QTest::keyClick(window, Qt::Key_B, Qt::ControlModifier);
            QCOMPARE(window->property("bookmarkCount").toInt(), 1);
            QTest::keyClick(window, Qt::Key_End, Qt::ControlModifier);
            QTest::keyClick(window, Qt::Key_F2);
            QCOMPARE(editorNow()->property("cursorPosition").toInt(), 14); // start of line 2
            QMetaObject::invokeMethod(window, "removeBookmarked", Q_ARG(QVariant, false));
            QCOMPARE(text(), QString("bob@Yahoo!.com\n"));
            editorNow()->property("textDocument").value<QQuickTextDocument *>()->setModified(false);
        }

        // Ctrl+Shift+G selects lines N to M; Ctrl+Shift+X cuts bookmarked lines to the clipboard.
        {
            const QString five = dir.filePath("five.txt");
            QFile file(five);
            QVERIFY(file.open(QIODevice::WriteOnly));
            file.write("l1\nl2\nl3\nl4\nl5");
            file.close();
            backend.openFile(five);
            QTRY_COMPARE(text(), QString("l1\nl2\nl3\nl4\nl5"));
            editorNow()->forceActiveFocus();
            auto *doc = editorNow()->property("textDocument").value<QQuickTextDocument *>();

            // The backend span: whole lines, either order, newline included except on the last line.
            QCOMPARE(backend.lineRangeSpan(doc, 2, 3), (QVariantList{3, 9}));
            QCOMPARE(backend.lineRangeSpan(doc, 3, 2), (QVariantList{3, 9}));
            QCOMPARE(backend.lineRangeSpan(doc, 4, 5), (QVariantList{9, 14}));
            QCOMPARE(backend.lineRangeSpan(doc, 0, 2), QVariantList());
            QCOMPARE(backend.lineRangeSpan(doc, 2, 6), QVariantList());

            QTest::keyClick(window, Qt::Key_Home, Qt::ControlModifier);
            QTest::keyClick(window, Qt::Key_Down);                       // line 2
            QTest::keyClick(window, Qt::Key_G, Qt::ControlModifier | Qt::ShiftModifier);
            QVERIFY(window->property("selectLinesOpen").toBool());
            auto *fromField = window->findChild<QQuickItem *>("selectFromField");
            QVERIFY(fromField);
            QCOMPARE(fromField->property("text").toString(), QString("2")); // starts at the cursor line
            shot(window, "select-lines-dialog");
            typeText(window, "9");                                        // "to" field has focus
            QTest::keyClick(window, Qt::Key_Return);
            QVERIFY(window->property("selectLinesOpen").toBool());        // out of range: stays open
            QTest::keyClick(window, Qt::Key_Backspace);
            typeText(window, "4");
            QTest::keyClick(window, Qt::Key_Return);
            QVERIFY(!window->property("selectLinesOpen").toBool());
            QCOMPARE(editorNow()->property("selectedText").toString().replace(QChar(0x2029), '\n'), QString("l2\nl3\nl4\n"));

            // Ctrl+X after the range select cuts exactly those lines.
            QTest::keyClick(window, Qt::Key_X, Qt::ControlModifier);
            QCOMPARE(text(), QString("l1\nl5"));
            QTest::keyClick(window, Qt::Key_Z, Qt::ControlModifier);
            QCOMPARE(text(), QString("l1\nl2\nl3\nl4\nl5"));

            // Ctrl+click a line, Shift+click another: every whole line in between is selected,
            // in either direction, in the text or in the line-number gutter.
            {
                auto *ed = editorNow();
                auto *gutter = window->property("lineNumbers").value<QQuickItem *>();   // fills the gutter
                QVERIFY(gutter);
                auto lineRect = [&](int line) {      // 1-based line of "l1\nl2\nl3\nl4\nl5"
                    QRectF r;
                    QMetaObject::invokeMethod(ed, "positionToRectangle", Q_RETURN_ARG(QRectF, r), Q_ARG(int, 3 * (line - 1) + 1));
                    return r;
                };
                auto inText = [&](int line) {
                    const QRectF r = lineRect(line);
                    return ed->mapToScene(QPointF(r.x() + 2, r.center().y())).toPoint();
                };
                auto inGutter = [&](int line) {
                    const QPointF p = ed->mapToItem(gutter, QPointF(0, lineRect(line).center().y()));
                    return gutter->mapToScene(QPointF(gutter->width() / 2, p.y())).toPoint();
                };
                auto click = [&](Qt::KeyboardModifiers mods, QPoint at) {
                    QTest::mouseClick(window, Qt::LeftButton, mods, at);
                    QTest::qWait(QGuiApplication::styleHints()->mouseDoubleClickInterval() + 20);
                };
                auto selected = [&] { return ed->property("selectedText").toString().replace(QChar(0x2029), '\n'); };

                click(Qt::ControlModifier, inText(2));
                QVERIFY(backend.status().startsWith("Line 2 marked"));
                click(Qt::ShiftModifier, inText(4));
                QCOMPARE(selected(), QString("l2\nl3\nl4\n"));
                QVERIFY(backend.status().startsWith("Selected 3 lines (2 to 4)"));
                shot(window, "click-select-lines");
                // The gutter highlights exactly the selected lines' numbers (2 to 4, not 5,
                // where the selection's end sits at the start of the line).
                QCOMPARE(gutter->property("selectedFirstLine").toInt(), 1);
                QCOMPARE(gutter->property("selectedLastLine").toInt(), 3);
                {
                    const QImage img = window->grabWindow();
                    auto at = [&](int line) {
                        const QPoint p = inGutter(line);
                        return img.pixelColor(gutter->mapToScene(QPointF(4, 0)).toPoint().x(), p.y());
                    };
                    QVERIFY(at(3) != at(1));
                    QCOMPARE(at(2), at(4));
                    QCOMPARE(at(1), at(5));
                }

                click(Qt::ControlModifier, inText(4));
                click(Qt::ShiftModifier, inText(1));
                QCOMPARE(selected(), QString("l1\nl2\nl3\nl4\n"));
                click(Qt::ShiftModifier, inText(5));                     // the mark stays: re-aim the range
                QCOMPARE(selected(), QString("l4\nl5"));

                // A plain click drops the mark: Shift+click then extends from the cursor as usual.
                click({}, inText(1));
                QCOMPARE(gutter->property("selectedFirstLine").toInt(), -1);   // no selection, no band
                QCOMPARE(window->property("lineAnchor").toInt(), -1);
                click(Qt::ShiftModifier, inText(3));
                QCOMPARE(selected(), QString("1\nl2\nl"));

                // The same in the gutter, where a plain click still bookmarks.
                click(Qt::ControlModifier, inGutter(5));
                click(Qt::ShiftModifier, inGutter(3));
                QCOMPARE(selected(), QString("l3\nl4\nl5"));
                QCOMPARE(window->property("bookmarkCount").toInt(), 0);
                QCOMPARE(text(), QString("l1\nl2\nl3\nl4\nl5"));

                // One gesture: cursor on line 2, Ctrl+Shift+click line 4.
                click({}, inText(1));
                QTest::keyClick(window, Qt::Key_Down);
                click(Qt::ControlModifier | Qt::ShiftModifier, inText(4));
                QCOMPARE(selected(), QString("l2\nl3\nl4\n"));
                shot(window, "ctrl-shift-click-lines");
                click(Qt::ControlModifier | Qt::ShiftModifier, inText(1));   // re-aim from line 2
                QCOMPARE(selected(), QString("l1\nl2\n"));
                click({}, inText(3));                                         // and in the gutter
                click(Qt::ControlModifier | Qt::ShiftModifier, inGutter(5));
                QCOMPARE(selected(), QString("l3\nl4\nl5"));
                QCOMPARE(window->property("bookmarkCount").toInt(), 0);

                // Typing drops the mark too (its line number may no longer mean the same line).
                click(Qt::ControlModifier, inText(2));
                QTest::keyClick(window, Qt::Key_End);
                typeText(window, "x");
                QCOMPARE(window->property("lineAnchor").toInt(), -1);
                QTest::keyClick(window, Qt::Key_Z, Qt::ControlModifier);
                QCOMPARE(text(), QString("l1\nl2\nl3\nl4\nl5"));
            }

            // Bookmark lines 2 and 4, cut them: on the clipboard, gone from the text, one undo back.
            QTest::keyClick(window, Qt::Key_Home, Qt::ControlModifier);
            QTest::keyClick(window, Qt::Key_Down);
            QTest::keyClick(window, Qt::Key_B, Qt::ControlModifier);
            QTest::keyClick(window, Qt::Key_Down);
            QTest::keyClick(window, Qt::Key_Down);
            QTest::keyClick(window, Qt::Key_B, Qt::ControlModifier);
            QCOMPARE(window->property("bookmarkCount").toInt(), 2);
            shot(window, "bookmarks-cut-button");
            QTest::keyClick(window, Qt::Key_X, Qt::ControlModifier | Qt::ShiftModifier);
            QCOMPARE(text(), QString("l1\nl3\nl5"));
            QCOMPARE(QGuiApplication::clipboard()->text(), QString("l2\nl4"));
            QCOMPARE(window->property("bookmarkCount").toInt(), 0);
            QVERIFY(backend.status().startsWith("Cut 2 bookmarked lines"));
            QTest::keyClick(window, Qt::Key_Z, Qt::ControlModifier);
            QCOMPARE(text(), QString("l1\nl2\nl3\nl4\nl5"));

            // With nothing bookmarked it says so instead of doing nothing.
            QTest::keyClick(window, Qt::Key_X, Qt::ControlModifier | Qt::ShiftModifier);
            QCOMPARE(text(), QString("l1\nl2\nl3\nl4\nl5"));
            QVERIFY(backend.status().startsWith("Nothing is bookmarked"));
            doc->setModified(false);
        }

        // A long list (the shape that froze the app: 2 MB, 80k lines) stays
        // responsive: select all, sort, and find with 80,000 matches.
        {
            const QString list = dir.filePath("list.txt");
            QFile file(list);
            QVERIFY(file.open(QIODevice::WriteOnly));
            for (int i = 0; i < 80000; ++i)
                file.write(QByteArray::number(i * 7919 % 100003) + "@gmail.com\n");
            file.close();
            editorNow()->property("textDocument").value<QQuickTextDocument *>()->setModified(false);
            backend.openFile(list);
            QTRY_VERIFY(text().startsWith("0@gmail.com\n"));
            editorNow()->forceActiveFocus();

            QElapsedTimer timer;
            timer.start();
            QTest::keyClick(window, Qt::Key_A, Qt::ControlModifier);
            QTest::keyClick(window, Qt::Key_L, Qt::ControlModifier | Qt::ShiftModifier);
            QTest::keyClick(window, Qt::Key_F, Qt::ControlModifier);
            typeText(window, "gm");
            QTRY_COMPARE(window->property("matches").toList().size(), 80000);
            // Only the matches on screen get a box.
            const int boxes = window->property("visibleMatches").toList().size();
            QVERIFY2(boxes > 0 && boxes <= 400, qPrintable(QString::number(boxes)));
            QVERIFY2(timer.elapsed() < 8000, qPrintable(QString("took %1 ms").arg(timer.elapsed())));
            QTest::keyClick(window, Qt::Key_Escape);

            // Selecting lines 10 to 70,000 of the 80k-line list is immediate.
            timer.restart();
            QVariant error;
            QMetaObject::invokeMethod(window, "selectLines", Q_RETURN_ARG(QVariant, error), Q_ARG(QVariant, 10), Q_ARG(QVariant, 70000));
            QCOMPARE(error.toString(), QString());
            QCOMPARE(editorNow()->property("selectedText").toString().count(QLatin1Char('\n')), 69991);
            QVERIFY2(timer.elapsed() < 1000, qPrintable(QString("select took %1 ms").arg(timer.elapsed())));

            // The click path over the same 80k-line list: mark line 3, select to line 70,000.
            timer.restart();
            QMetaObject::invokeMethod(window, "markLineAnchor", Q_ARG(QVariant, 2));
            QMetaObject::invokeMethod(window, "selectToLineAnchor", Q_ARG(QVariant, 69999));
            QCOMPARE(editorNow()->property("selectedText").toString().count(QLatin1Char('\n')), 69998);
            QVERIFY2(timer.elapsed() < 1000, qPrintable(QString("click select took %1 ms").arg(timer.elapsed())));
            editorNow()->property("textDocument").value<QQuickTextDocument *>()->setModified(false);
        }

        // Markdown opens with a rendered preview.
        const QString md = dir.filePath("notes.md");
        {
            QFile file(md);
            QVERIFY(file.open(QIODevice::WriteOnly));
            file.write("# Title\n\nText with **bold**.\n");
        }
        editorNow()->property("textDocument").value<QQuickTextDocument *>()->setModified(false);
        backend.openFile(md);
        QCOMPARE(backend.language(), QString("markdown"));
        auto *preview = window->findChild<QQuickItem *>("markdownView");
        QVERIFY(preview);
        QTRY_VERIFY(preview->property("markdown").toString().contains("Title"));
        QVERIFY(preview->property("contentHeight").toReal() > 40);
        // Source or preview, never both side by side: Ctrl+E switches between the two.
        QVERIFY(window->property("showPreview").toBool());
        QVERIFY(!window->property("showSource").toBool());
        QTest::keyClick(window, Qt::Key_E, Qt::ControlModifier);
        QVERIFY(window->property("showSource").toBool());
        QVERIFY(!window->property("showPreview").toBool());
        QTest::keyClick(window, Qt::Key_E, Qt::ControlModifier);
        QVERIFY(window->property("showPreview").toBool());
        QVERIFY(!window->property("showSource").toBool());
        editorNow()->property("textDocument").value<QQuickTextDocument *>()->setModified(false);

        // Tabs: each file in its own tab with its own text, unsaved state, undo and bookmarks.
        {
            const QString a = write(dir, "alpha one\nalpha two\n");
            const QString b = write(dir, "beta one\nbeta two\nbeta three\n");
            const int before = tabs.count();
            tabs.openPaths({a, b});
            QCOMPARE(tabs.count(), before + 2);
            QCOMPARE(tabs.currentBackend()->filePath(), QFileInfo(b).absoluteFilePath());
            QTRY_COMPARE(text(), QString("beta one\nbeta two\nbeta three\n"));
            QVERIFY(!window->property("dirty").toBool());              // a file just opened is clean
            QVERIFY(!tabs.at(tabs.currentIndex() - 1)->modified());
            editorNow()->forceActiveFocus();
            const int tabB = tabs.currentIndex();
            const int tabA = tabB - 1;

            // Edit B and bookmark a line in it.
            QTest::keyClick(window, Qt::Key_Home, Qt::ControlModifier);
            typeText(window, "X");
            QVERIFY(window->property("dirty").toBool());
            QTest::keyClick(window, Qt::Key_B, Qt::ControlModifier);
            QCOMPARE(window->property("bookmarkCount").toInt(), 1);

            // Zooming is not an edit.
            tabs.setCurrentIndex(tabA);
            QVERIFY(!window->property("dirty").toBool());
            QTest::keyClick(window, Qt::Key_Equal, Qt::ControlModifier);
            QTest::keyClick(window, Qt::Key_0, Qt::ControlModifier);
            QVERIFY(!window->property("dirty").toBool());
            tabs.setCurrentIndex(tabB);

            // Ctrl+PgUp shows A: its own text, clean, no bookmarks.
            QTest::keyClick(window, Qt::Key_PageUp, Qt::ControlModifier);
            QCOMPARE(tabs.currentIndex(), tabA);
            QCOMPARE(text(), QString("alpha one\nalpha two\n"));
            QVERIFY(!window->property("dirty").toBool());
            QCOMPARE(window->property("bookmarkCount").toInt(), 0);

            // Back to B: the edit, the bookmark and the undo history are still there.
            QTest::keyClick(window, Qt::Key_Tab, Qt::ControlModifier);
            QCOMPARE(tabs.currentIndex(), tabB);
            QCOMPARE(text(), QString("Xbeta one\nbeta two\nbeta three\n"));
            QVERIFY(window->property("dirty").toBool());
            QCOMPARE(window->property("bookmarkCount").toInt(), 1);
            QCOMPARE(editorNow()->property("cursorPosition").toInt(), 1);   // where the cursor was
            QTest::keyClick(window, Qt::Key_Z, Qt::ControlModifier);
            QCOMPARE(text(), QString("beta one\nbeta two\nbeta three\n"));
            typeText(window, "Y");

            // Opening a file that is already open switches to its tab.
            tabs.openPaths({a});
            QCOMPARE(tabs.currentIndex(), tabA);
            QCOMPARE(tabs.count(), before + 2);
            tabs.setCurrentIndex(tabB);

            // Ctrl+W on a tab with unsaved changes asks; "Don't save" closes it.
            QTest::keyClick(window, Qt::Key_W, Qt::ControlModifier);
            QVERIFY(window->property("unsavedOpen").toBool());
            QCOMPARE(tabs.count(), before + 2);
            auto *dontSave = window->findChild<QQuickItem *>("dontSaveButton");
            QVERIFY(dontSave);
            QMetaObject::invokeMethod(dontSave, "clicked");
            QCOMPARE(tabs.count(), before + 1);
            QCOMPARE(read(b), QByteArray("beta one\nbeta two\nbeta three\n"));   // file untouched
            QCOMPARE(text(), QString("alpha one\nalpha two\n"));

            // Ctrl+T makes a new file in the folder of the file on screen, and opens it.
            QTest::keyClick(window, Qt::Key_T, Qt::ControlModifier);
            QCOMPARE(tabs.count(), before + 2);
            const QString made = dir.filePath("New text file.txt");
            QVERIFY(QFile::exists(made));
            QCOMPARE(tabs.currentBackend()->filePath(), QFileInfo(made).absoluteFilePath());
            QTRY_COMPARE(text(), QString());
            tabs.openPaths({b});
            QCOMPARE(tabs.count(), before + 3);
            QTRY_COMPARE(text(), QString("beta one\nbeta two\nbeta three\n"));
            shot(window, "tabs");

            // Right-click a tab -> Rename: the file is renamed on disk and the tab follows it.
            {
                const int current = tabs.currentIndex();
                auto *strip = window->findChild<QQuickItem *>("tabStrip");
                QVERIFY(strip);
                QQuickItem *cell = nullptr;
                QMetaObject::invokeMethod(strip, "itemAtIndex", Q_RETURN_ARG(QQuickItem *, cell), Q_ARG(int, current));
                QVERIFY(cell);
                QTest::mouseClick(window, Qt::RightButton, {}, cell->mapToScene(QPointF(30, cell->height() / 2)).toPoint());
                QCOMPARE(window->property("tabMenuIndex").toInt(), current);
                auto *renameItem = window->findChild<QObject *>("tabMenuRename");
                QVERIFY(renameItem);
                QTRY_VERIFY(renameItem->property("visible").toBool());
                QTest::qWait(300);   // the menu's open animation
                shot(window, "tab-menu");
                auto *renameItemView = qobject_cast<QQuickItem *>(renameItem);
                QVERIFY(renameItemView);
                // The menu opens where the tab was clicked, not in a corner.
                QVERIFY(qAbs(renameItemView->mapToScene(QPointF(0, 0)).y() - cell->mapToScene(QPointF(0, cell->height() / 2)).y()) < 40);
                QTest::mouseClick(window, Qt::LeftButton, {},
                                  renameItemView->mapToScene(QPointF(renameItemView->width() / 2, renameItemView->height() / 2)).toPoint());
                QTRY_VERIFY(!renameItemView->isVisible());   // the menu closed
                QCOMPARE(window->property("renameIndex").toInt(), current);
                auto *field = window->findChild<QQuickItem *>("renameField");
                QVERIFY(field);
                QTRY_VERIFY(field->hasActiveFocus());
                QCOMPARE(field->property("selectedText").toString(), QFileInfo(b).completeBaseName());
                typeText(window, "renamed");                  // types over the name, keeps ".txt"
                shot(window, "rename");
                QTest::keyClick(window, Qt::Key_Return);
                QCOMPARE(window->property("renameIndex").toInt(), -1);
                const QString renamed = dir.filePath("renamed.txt");
                QVERIFY(!QFile::exists(b));
                QCOMPARE(read(renamed), QByteArray("beta one\nbeta two\nbeta three\n"));
                QCOMPARE(tabs.currentBackend()->filePath(), QFileInfo(renamed).absoluteFilePath());
                QCOMPARE(tabs.currentBackend()->fileName(), QString("renamed.txt"));

                // Ctrl+R onto a name that exists: refused, said in the box, nothing touched.
                QTest::keyClick(window, Qt::Key_R, Qt::ControlModifier);
                QTRY_VERIFY(field->hasActiveFocus());
                QTest::keyClick(window, Qt::Key_A, Qt::ControlModifier);
                const QByteArray other = QFileInfo(a).fileName().toUtf8();
                typeText(window, other.constData());
                QTest::keyClick(window, Qt::Key_Return);
                QCOMPARE(window->property("renameIndex").toInt(), current);   // still open
                QVERIFY(!tabs.currentBackend()->error().isEmpty());
                QVERIFY(QFile::exists(renamed));
                QCOMPARE(read(a), QByteArray("alpha one\nalpha two\n"));
                QTest::keyClick(window, Qt::Key_Escape);
                QCOMPARE(window->property("renameIndex").toInt(), -1);
            }

            // Autosave: an edit is on disk a moment later, nothing to ask about when closing.
            {
                prefs->setProperty("autoSave", true);
                QVERIFY(tabs.autoSave());
                tabs.setCurrentIndex(tabs.indexOfPath(made));
                QTRY_VERIFY(editorNow()->hasActiveFocus());
                typeText(window, "saved by itself");
                QVERIFY(window->property("dirty").toBool());
                QTRY_COMPARE_WITH_TIMEOUT(read(made), QByteArray("saved by itself"), 4000);
                QVERIFY(!window->property("dirty").toBool());
                // Ctrl+W right after typing: saved first, closed without asking.
                typeText(window, "!");
                const int countBefore = tabs.count();
                QTest::keyClick(window, Qt::Key_W, Qt::ControlModifier);
                QVERIFY(!window->property("unsavedOpen").toBool());
                QCOMPARE(tabs.count(), countBefore - 1);
                QCOMPARE(read(made), QByteArray("saved by itself!"));
                // + with no file open anywhere: the default folder (here the test's folder).
                prefs->setProperty("autoSave", false);
            }

            // A clean tab closes without asking; the last tab is replaced by a blank one.
            while (tabs.count() > 1)
                QMetaObject::invokeMethod(window, "closeTab", Q_ARG(QVariant, tabs.count() - 1));
            QVERIFY(!window->property("unsavedOpen").toBool());
            QMetaObject::invokeMethod(window, "closeTab", Q_ARG(QVariant, 0));
            QCOMPARE(tabs.count(), 1);
            QCOMPARE(text(), QString());
        }
    }

    // How long each everyday key takes on big files. Every step must feel instant (budgets below).
    void everydayKeysAreFastOnBigFiles()
    {
        QTemporaryDir dir;
        QQuickStyle::setStyle("Material");
        QTemporaryDir themeDir;
        Theme theme(themeDir.path());
        Tabs tabs;
        QQmlApplicationEngine engine;
        engine.rootContext()->setContextProperty("theme", &theme);
        engine.rootContext()->setContextProperty("tabs", &tabs);
        engine.load(QUrl("qrc:/Main.qml"));
        auto *window = qobject_cast<QQuickWindow *>(engine.rootObjects().constFirst());
        QVERIFY(window);
        window->findChild<QObject *>("prefs")->setProperty("autoSave", false);   // timed by hand below
        window->requestActivate();
        QVERIFY(QTest::qWaitForWindowActive(window));
        // One editor per tab: always ask the window for the current one.
        auto editorNow = [window] { return window->property("editor").value<QQuickItem *>(); };
        QVERIFY(editorNow());

        struct Shape { const char *name; int lines; int width; };
        for (const Shape shape : {Shape{"80k lines, 2 MB", 80000, 14}, Shape{"8 MB", 200000, 32}}) {
            const QString path = dir.filePath(QString::fromLatin1(shape.name).left(3).trimmed() + ".txt");
            {
                QFile file(path);
                QVERIFY(file.open(QIODevice::WriteOnly));
                QByteArray pad(shape.width - 12, 'x');
                for (int i = 0; i < shape.lines; ++i)
                    file.write(QByteArray::number(i * 7919 % 100003) + "@gmail." + pad + "\n");
            }
            tabs.openPaths({path});
            QTRY_VERIFY(editorNow()->property("length").toInt() > 1000);
            QTest::qWait(50);
            editorNow()->forceActiveFocus();

            // Qt's TextEdit recounts every line on each edit (about 60 ms at 200,000 lines), so typing
            // on the 8 MB file gets a wider budget; everything else must stay instant.
            const bool huge = shape.lines > 100000;
            QElapsedTimer t;
            auto step = [&](const char *what, int budgetMs, const std::function<void()> &run) {
                t.start();
                run();
                QCoreApplication::processEvents();
                const qint64 ms = t.elapsed();
                qInfo().noquote() << QString("%1 | %2: %3 ms").arg(shape.name, what).arg(ms);
                QVERIFY2(ms <= budgetMs, qPrintable(QString("%1 %2 took %3 ms (budget %4)").arg(shape.name, what).arg(ms).arg(budgetMs)));
            };

            step("Ctrl+F opens the find bar", 100, [&] { QTest::keyClick(window, Qt::Key_F, Qt::ControlModifier); });
            step("type 1st letter in find", 150, [&] { QTest::keyClick(window, 'g'); });
            step("type 2nd letter in find", 150, [&] { QTest::keyClick(window, 'm'); });
            step("search runs (every match found)", huge ? 200 : 100, [&] { QMetaObject::invokeMethod(window, "recomputeMatches"); });
            QVERIFY(window->property("matches").toList().size() > 1000);
            step("Esc closes find", 60, [&] { QTest::keyClick(window, Qt::Key_Escape); });
            step("Ctrl+B bookmarks a line", 60, [&] { QTest::keyClick(window, Qt::Key_B, Qt::ControlModifier); });
            step("Ctrl+B again", 60, [&] { QTest::keyClick(window, Qt::Key_B, Qt::ControlModifier); });
            step("Ctrl+C one line", 30, [&] {
                QTest::keyClick(window, Qt::Key_Home);
                QTest::keyClick(window, Qt::Key_End, Qt::ShiftModifier);
                QTest::keyClick(window, Qt::Key_C, Qt::ControlModifier);
            });
            step("type a letter", huge ? 110 : 50, [&] { QTest::keyClick(window, Qt::Key_End); QTest::keyClick(window, 'q'); });
            step("Backspace", huge ? 110 : 50, [&] { QTest::keyClick(window, Qt::Key_Backspace); });
            step("Ctrl+V one line", huge ? 120 : 60, [&] { QTest::keyClick(window, Qt::Key_End); QTest::keyClick(window, Qt::Key_V, Qt::ControlModifier); });
            step("Ctrl+A then Ctrl+C everything", 400, [&] {
                QTest::keyClick(window, Qt::Key_A, Qt::ControlModifier);
                QTest::keyClick(window, Qt::Key_C, Qt::ControlModifier);
            });
            step("Ctrl+V everything at the end", huge ? 3500 : 2000, [&] {
                QTest::keyClick(window, Qt::Key_End, Qt::ControlModifier);
                QTest::keyClick(window, Qt::Key_V, Qt::ControlModifier);
            });
            step("Ctrl+Z", 1500, [&] { QTest::keyClick(window, Qt::Key_Z, Qt::ControlModifier); });
            // What autosave costs once you stop typing: the whole file written to disk.
            typeText(window, "z");
            bool savedNow = false;
            step("autosave writes the whole file", 150, [&] { savedNow = tabs.currentBackend()->saveNow(); });
            QVERIFY(savedNow);
            QVERIFY(!tabs.currentBackend()->modified());
            step("switch to the other tab", 200, [&] { QTest::keyClick(window, Qt::Key_PageUp, Qt::ControlModifier); });
            step("switch back", 200, [&] { QTest::keyClick(window, Qt::Key_PageDown, Qt::ControlModifier); });
            tabs.currentBackend()->markSaved();
        }
    }

private:
    // SHOSAI_SHOTS=<dir> bin/test saves a PNG of the window at named steps, to look at.
    static void shot(QQuickWindow *window, const char *name)
    {
        const QString dir = qEnvironmentVariable("SHOSAI_SHOTS");
        if (!dir.isEmpty())
            window->grabWindow().save(QDir(dir).filePath(QString::fromLatin1(name) + ".png"));
    }

    // QTest::keyClicks only takes widgets.
    static void typeText(QWindow *window, const char *text)
    {
        for (const char *c = text; *c; ++c)
            QTest::keyClick(window, *c);
    }

    static QString write(const QTemporaryDir &dir, const QByteArray &contents)
    {
        static int counter = 0;
        const QString path = dir.filePath(QStringLiteral("file%1.txt").arg(counter++));
        QFile file(path);
        if (!file.open(QIODevice::WriteOnly))
            return {};
        file.write(contents);
        file.close();
        return path;
    }

    static QByteArray read(const QString &path)
    {
        QFile file(path);
        if (!file.open(QIODevice::ReadOnly))
            return {};
        return file.readAll();
    }
};

QTEST_MAIN(ShosaiTests)
#include "shosai_tests.moc"
