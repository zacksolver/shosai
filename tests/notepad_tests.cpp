#include <QDir>
#include <QFile>
#include <QTemporaryDir>
#include <QSignalSpy>
#include <QtTest>

#include "backend.h"
#include "fileops.h"
#include "lineindex.h"
#include "textmodel.h"
#include "theme.h"

class NotepadTests : public QObject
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
        backend.openFile(path);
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
        backend.openFile(path);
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
        backend.openFile(path);
        QTRY_VERIFY_WITH_TIMEOUT(backend.hasFile(), 5000);

        backend.toggleMark(1);
        backend.toggleMark(3);
        QCOMPARE(backend.markCount(), 2);

        backend.copyMarked();
        QTRY_VERIFY_WITH_TIMEOUT(QFile::exists(path + ".marked.txt"), 5000);
        QCOMPARE(read(path + ".marked.txt"), QByteArray("one\nthree\n"));
        QCOMPARE(read(path), QByteArray("zero\none\ntwo\nthree\n"));
    }

private:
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

QTEST_MAIN(NotepadTests)
#include "notepad_tests.moc"
