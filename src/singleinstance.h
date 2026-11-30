#pragma once
#include <QObject>
#include <QByteArray>
#include <QString>
#include <QStringList>

class QLocalServer;

// One Shosai window per Hyprland workspace. No GUI types.
class SingleInstance : public QObject
{
    Q_OBJECT
public:
    explicit SingleInstance(const QString &appClass = QStringLiteral("shosai"),
                            QObject *parent = nullptr);

    // Pure: pid of a client of class appClass on activeWorkspaceId, not ownPid; -1 if none.
    static qint64 pickWindowPid(const QByteArray &clientsJson, int activeWorkspaceId,
                                qint64 ownPid, const QString &appClass);

    // Client: hand paths (made absolute) to the window on the active workspace and focus it.
    // True only when that window acknowledged. Empty paths still focus the window.
    bool forward(const QStringList &paths);

    // Server: listen on "shosai-<pid>"; emits openRequested for each message.
    bool listen();

    // Test hooks: override the pid used for the server name / target (and skip Hyprland).
    void setServerPidForTest(qint64 pid) { m_testPid = pid; }
    static QString serverName(qint64 pid);

signals:
    void openRequested(const QStringList &paths);

private:
    QString m_class;
    qint64 m_testPid = -1;
    QLocalServer *m_server = nullptr;
};
