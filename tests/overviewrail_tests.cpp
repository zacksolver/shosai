#include "bookmarks.h"
#include "overviewrail.h"

#include <QImage>
#include <QPainter>
#include <QTextDocument>
#include <QtTest>
#include <cmath>

class OverviewRailTests : public QObject
{
    Q_OBJECT
private slots:
    void tickStepIsNice_data()
    {
        QTest::addColumn<qint64>("lines");
        QTest::newRow("3") << qint64(3);
        QTest::newRow("96") << qint64(96);
        QTest::newRow("80k") << qint64(80000);
        QTest::newRow("400M") << qint64(400000000);
    }
    void tickStepIsNice()
    {
        QFETCH(qint64, lines);
        const qreal h = 700;
        const qint64 step = OverviewRail::tickStep(lines, h, 48);
        qint64 m = step;
        while (m >= 10 && m % 10 == 0)
            m /= 10;
        QVERIFY2(m == 1 || m == 2 || m == 5, qPrintable(QString::number(step)));
        QVERIFY(step * h / double(lines - 1) >= 48 - 1e-9);
        // The next smaller nice step would be too tight (minimal choice).
        if (step > 1) {
            const qint64 smaller = (m == 1) ? step / 2 * 1 : (m == 2 ? step / 2 : step * 2 / 5);
            QVERIFY(smaller * h / double(lines - 1) < 48 || smaller == step);
        }
    }
    void mappingInverts()
    {
        for (qint64 n : {qint64(3), qint64(96), qint64(400000000)}) {
            for (qreal line : {0.0, 1.0, double(n - 1) / 2, double(n - 1)}) {
                const qreal y = OverviewRail::lineToY(line, n, 4, 692);
                QVERIFY(qAbs(OverviewRail::yToLine(y, n, 4, 692) - line) < 1e-6 * double(n));
            }
            QCOMPARE(OverviewRail::lineToY(0, n, 4, 692), 4.0);
            QCOMPARE(OverviewRail::lineToY(n - 1, n, 4, 692), 696.0);
            QCOMPARE(OverviewRail::yToLine(-50, n, 4, 692), 0.0);
            QCOMPARE(OverviewRail::yToLine(9999, n, 4, 692), double(n - 1));
        }
        QCOMPARE(OverviewRail::groupDigits(1000000), QString("1,000,000"));
        QCOMPARE(OverviewRail::groupDigits(999), QString("999"));
    }
    void cachesFromDocument()
    {
        QTextDocument doc;
        QString text;
        for (int i = 0; i < 50; ++i)
            text += QString("line %1\n").arg(i);
        doc.setPlainText(text);
        Bookmarks::toggle(&doc, 3);
        Bookmarks::toggle(&doc, 20);
        const int a = doc.findBlockByNumber(5).position();
        const int b = doc.findBlockByNumber(5).position() + 3; // same line
        const int c = doc.findBlockByNumber(30).position() + 1;
        OverviewRail rail;
        rail.setMatchPositions({c, a, b});
        rail.rebuildFrom(&doc);
        QCOMPARE(rail.effectiveLineCount(), qint64(doc.blockCount()));
        QCOMPARE(rail.bookmarkLines(), (QVector<qint64>{3, 20}));
        QCOMPARE(rail.matchLineCache(), (QVector<qint64>{5, 30}));
    }
    void renders()
    {
        QTextDocument doc;
        QString text;
        for (int i = 0; i < 1000; ++i)
            text += QString("line %1\n").arg(i);
        doc.setPlainText(text);
        Bookmarks::toggle(&doc, 250);
        Bookmarks::toggle(&doc, 800);
        QList<int> pos;
        for (int l : {50, 120, 400, 500, 600, 900})
            pos << doc.findBlockByNumber(l).position();

        const QColor accent("#ff00ff");
        OverviewRail rail;
        rail.setSize(QSizeF(80, 700));
        rail.setAccentColor(accent);
        rail.setMatchColor(QColor("#ffaa00"));
        rail.setColor(QColor("#9aa0a6"));
        rail.setInkColor(QColor("#ffffff"));
        rail.setBackgroundColor(QColor("#202124"));
        rail.setLineColor(QColor("#3c4043"));
        rail.setMatchPositions(pos);
        rail.setSelectionFirstLine(300);
        rail.setSelectionLastLine(340);
        rail.setFirstVisibleLine(150);
        rail.setLastVisibleLine(210);
        rail.rebuildFrom(&doc);

        QImage img(80, 700, QImage::Format_ARGB32);
        img.fill(Qt::transparent);
        QPainter p(&img);
        rail.paint(&p);
        p.end();

        const int y = int(std::floor(OverviewRail::lineToY(250, 1001, 4, 692)));
        bool found = false;
        for (int x = 58; x < 72; ++x)
            found |= img.pixelColor(x, y) == accent;
        QVERIFY2(found, "no accent pixel at bookmark row");
        // Also not on a row with no bookmark.
        QVERIFY(img.pixelColor(64, y + 40) != accent);
        QSet<QRgb> colours;
        for (int yy = 0; yy < img.height(); ++yy)
            for (int x = 0; x < img.width(); ++x)
                colours.insert(img.pixel(x, yy));
        QVERIFY(colours.size() > 4);

        const QByteArray shot = qgetenv("RAIL_SHOT");
        if (!shot.isEmpty())
            QVERIFY(img.save(QString::fromLocal8Bit(shot)));
    }
};

QTEST_MAIN(OverviewRailTests)
#include "overviewrail_tests.moc"
