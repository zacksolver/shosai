#include "singleinstance.h"

#include <QCoreApplication>
#include <QDir>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLocalServer>
#include <QLocalSocket>

namespace {
constexpr int kTimeoutMs = 300;
// The window on this workspace may be busy for a moment (a big paste, a save): wait for it rather
// than opening a second window on the same workspace.
constexpr int kAckTimeoutMs = 4000;

QString hyprSocketPath()
{
    const QString rt = qEnvironmentVariable("XDG_RUNTIME_DIR");
    const QString sig = qEnvironmentVariable("HYPRLAND_INSTANCE_SIGNATURE");
    if (rt.isEmpty() || sig.isEmpty())
        return {};
    return rt + QStringLiteral("/hypr/") + sig + QStringLiteral("/.socket.sock");
}

// One connection per request; reads until the socket closes. Empty on any failure.
QByteArray hyprRequest(const QString &request)
{
    const QString path = hyprSocketPath();
    if (path.isEmpty())
        return {};
    QLocalSocket s;
    s.connectToServer(path);
    if (!s.waitForConnected(kTimeoutMs))
        return {};
    s.write(request.toUtf8());
    if (!s.waitForBytesWritten(kTimeoutMs))
        return {};
    QByteArray out;
    while (s.state() != QLocalSocket::UnconnectedState) {
        if (!s.waitForReadyRead(kTimeoutMs))
            break;
        out += s.readAll();
    }
    out += s.readAll();
    return out;
}
} // namespace

SingleInstance::SingleInstance(const QString &appClass, QObject *parent)
    : QObject(parent), m_class(appClass) {}

QString SingleInstance::serverName(qint64 pid)
{
    return QStringLiteral("shosai-") + QString::number(pid);
}

qint64 SingleInstance::pickWindowPid(const QByteArray &clientsJson, int activeWorkspaceId,
                                     qint64 ownPid, const QString &appClass)
{
    const QJsonDocument doc = QJsonDocument::fromJson(clientsJson);
    if (!doc.isArray())
        return -1;
    for (const QJsonValue &v : doc.array()) {
        const QJsonObject o = v.toObject();
        if (o.value(QStringLiteral("class")).toString() != appClass)
            continue;
        if (!o.value(QStringLiteral("workspace")).isObject()
            || o.value(QStringLiteral("workspace")).toObject()
                       .value(QStringLiteral("id")).toInt(-9999) != activeWorkspaceId)
            continue;
        const qint64 pid = static_cast<qint64>(o.value(QStringLiteral("pid")).toDouble(-1));
        if (pid > 0 && pid != ownPid)
            return pid;
    }
    return -1;
}

bool SingleInstance::forward(const QStringList &paths)
{
    QJsonArray arr;
    for (const QString &p : paths)
        arr.append(QDir::current().absoluteFilePath(p));
    const QByteArray msg = QJsonDocument(arr).toJson(QJsonDocument::Compact) + '\n';

    qint64 pid = m_testPid;
    const bool viaHypr = (pid <= 0);
    if (viaHypr) {
        const QByteArray ws = hyprRequest(QStringLiteral("j/activeworkspace"));
        const QJsonDocument wd = QJsonDocument::fromJson(ws);
        if (!wd.isObject() || !wd.object().contains(QStringLiteral("id")))
            return false;
        const int wsId = wd.object().value(QStringLiteral("id")).toInt();
        const QByteArray clients = hyprRequest(QStringLiteral("j/clients"));
        pid = pickWindowPid(clients, wsId, QCoreApplication::applicationPid(), m_class);
        if (pid <= 0)
            return false;
    }

    QLocalSocket s;
    s.connectToServer(serverName(pid));
    if (!s.waitForConnected(kTimeoutMs))
        return false;
    s.write(msg);
    if (!s.waitForBytesWritten(kTimeoutMs))
        return false;
    // Ack arrives only after the window accepted the paths.
    if (!s.waitForReadyRead(kAckTimeoutMs) || s.read(1) != "1")
        return false;
    s.disconnectFromServer();

    if (viaHypr) {
        // Hyprland 0.56+ (Lua config) takes a Lua dispatcher; older versions take the legacy form.
        const QByteArray r = hyprRequest(
            QStringLiteral("dispatch hl.dsp.focus({window=\"pid:%1\"})").arg(pid));
        if (r.startsWith("error"))
            hyprRequest(QStringLiteral("dispatch focuswindow pid:%1").arg(pid));
    }
    return true;
}

bool SingleInstance::listen()
{
    const QString name = serverName(m_testPid > 0 ? m_testPid : QCoreApplication::applicationPid());
    QLocalServer::removeServer(name);
    if (!m_server) {
        m_server = new QLocalServer(this);
        m_server->setSocketOptions(QLocalServer::UserAccessOption);
        connect(m_server, &QLocalServer::newConnection, this, [this] {
            while (QLocalSocket *c = m_server->nextPendingConnection()) {
                auto *buf = new QByteArray;
                connect(c, &QLocalSocket::readyRead, c, [this, c, buf] {
                    *buf += c->readAll();
                    const int nl = buf->indexOf('\n');
                    if (nl < 0)
                        return;
                    QStringList paths;
                    const QJsonDocument d = QJsonDocument::fromJson(buf->left(nl));
                    for (const QJsonValue &v : d.array())
                        paths << v.toString();
                    buf->clear();
                    emit openRequested(paths);
                    c->write("1");
                    c->flush();
                });
                connect(c, &QLocalSocket::disconnected, c, [c, buf] { delete buf; c->deleteLater(); });
            }
        });
    }
    return m_server->listen(name);
}
