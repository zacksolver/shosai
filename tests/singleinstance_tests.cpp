#include <QtTest>
#include <QDir>
#include <QSignalSpy>
#include <QThread>
#include "singleinstance.h"

static QByteArray clients(const QString &cls, int ws, qint64 pid)
{
    return QStringLiteral(R"([{"address":"0x1","mapped":true,"class":"%1","title":"t",
        "workspace":{"id":%2,"name":"%2"},"pid":%3}])").arg(cls).arg(ws).arg(pid).toUtf8();
}

class SingleInstanceTests : public QObject
{
    Q_OBJECT
private slots:
    void pickMatch() { QCOMPARE(SingleInstance::pickWindowPid(clients("shosai", 2, 100), 2, 1, "shosai"), 100); }
    void pickWrongWorkspace() { QCOMPARE(SingleInstance::pickWindowPid(clients("shosai", 3, 100), 2, 1, "shosai"), -1); }
    void pickOwnPid() { QCOMPARE(SingleInstance::pickWindowPid(clients("shosai", 2, 100), 2, 100, "shosai"), -1); }
    void pickOtherClass() { QCOMPARE(SingleInstance::pickWindowPid(clients("spotify", 2, 100), 2, 1, "shosai"), -1); }
    void pickEmpty() { QCOMPARE(SingleInstance::pickWindowPid("[]", 2, 1, "shosai"), -1); }
    void pickMalformed()
    {
        QCOMPARE(SingleInstance::pickWindowPid("{not json", 2, 1, "shosai"), -1);
        QCOMPARE(SingleInstance::pickWindowPid("", 2, 1, "shosai"), -1);
    }
    void pickSkipsToLaterMatch()
    {
        const QByteArray j = R"([{"class":"shosai","workspace":{"id":1},"pid":5},
            {"class":"shosai","workspace":{"id":2},"pid":7}])";
        QCOMPARE(SingleInstance::pickWindowPid(j, 2, 1, "shosai"), 7);
    }

    void roundTrip()
    {
        SingleInstance server;
        server.setServerPidForTest(987654);
        QVERIFY(server.listen());
        QSignalSpy spy(&server, &SingleInstance::openRequested);

        // Client must run in another thread: its waits block, the server needs the event loop.
        bool ok = false;
        QThread *t = QThread::create([&ok] {
            SingleInstance client;
            client.setServerPidForTest(987654);
            ok = client.forward({"rel/a.txt", "/abs/b with space.txt"});
        });
        t->start();
        QVERIFY(QTest::qWaitFor([t] { return t->isFinished(); }, 3000));
        t->wait();
        delete t;
        QVERIFY(ok);
        QCOMPARE(spy.count(), 1);
        const QStringList got = spy.at(0).at(0).toStringList();
        QCOMPARE(got.value(0), QDir::current().absoluteFilePath("rel/a.txt"));
        QCOMPARE(got.value(1), QString("/abs/b with space.txt"));
    }

    void emptyPathsStillAck()
    {
        SingleInstance server;
        server.setServerPidForTest(987655);
        QVERIFY(server.listen());
        QSignalSpy spy(&server, &SingleInstance::openRequested);
        bool ok = false;
        QThread *t = QThread::create([&ok] {
            SingleInstance c; c.setServerPidForTest(987655); ok = c.forward({});
        });
        t->start();
        QVERIFY(QTest::qWaitFor([t] { return t->isFinished(); }, 3000));
        t->wait(); delete t;
        QVERIFY(ok);
        QCOMPARE(spy.count(), 1);
        QVERIFY(spy.at(0).at(0).toStringList().isEmpty());
    }

    void noServerReturnsFalse()
    {
        SingleInstance c;
        c.setServerPidForTest(987656);
        QVERIFY(!c.forward({"x"}));
    }
};

QTEST_MAIN(SingleInstanceTests)
#include "singleinstance_tests.moc"
