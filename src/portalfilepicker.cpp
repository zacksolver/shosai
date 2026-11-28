#include "portalfilepicker.h"

#include <QDBusConnection>
#include <QDBusMessage>
#include <QRandomGenerator>
#include <QUrl>

PortalFilePicker::PortalFilePicker(QObject *parent)
    : QObject(parent)
{
}

void PortalFilePicker::open()
{
    if (m_pending)
        return;

    QDBusConnection bus = QDBusConnection::sessionBus();
    if (!bus.isConnected()) {
        emit failed(tr("The desktop portal is not running, so the file chooser cannot open."));
        return;
    }

    const QString token = QStringLiteral("notepad%1").arg(QRandomGenerator::global()->generate());

    // The request object path is predictable from our unique bus name and the
    // handle token, so the response can be subscribed to before the call.
    QString sender = bus.baseService();
    if (sender.startsWith(QLatin1Char(':')))
        sender.remove(0, 1);
    sender.replace(QLatin1Char('.'), QLatin1Char('_'));
    m_requestPath = QStringLiteral("/org/freedesktop/portal/desktop/request/%1/%2").arg(sender, token);

    bus.connect(QStringLiteral("org.freedesktop.portal.Desktop"), m_requestPath,
                QStringLiteral("org.freedesktop.portal.Request"), QStringLiteral("Response"),
                this, SLOT(onResponse(uint, QVariantMap)));

    QVariantMap options;
    options.insert(QStringLiteral("handle_token"), token);
    options.insert(QStringLiteral("multiple"), false);

    QDBusMessage message = QDBusMessage::createMethodCall(
        QStringLiteral("org.freedesktop.portal.Desktop"),
        QStringLiteral("/org/freedesktop/portal/desktop"),
        QStringLiteral("org.freedesktop.portal.FileChooser"),
        QStringLiteral("OpenFile"));
    message << QString() << tr("Open a text file") << options;

    m_pending = true;
    const QDBusMessage reply = bus.call(message);
    if (reply.type() == QDBusMessage::ErrorMessage) {
        m_pending = false;
        bus.disconnect(QStringLiteral("org.freedesktop.portal.Desktop"), m_requestPath,
                       QStringLiteral("org.freedesktop.portal.Request"), QStringLiteral("Response"),
                       this, SLOT(onResponse(uint, QVariantMap)));
        emit failed(reply.errorMessage());
    }
}

void PortalFilePicker::onResponse(uint response, const QVariantMap &results)
{
    m_pending = false;
    QDBusConnection::sessionBus().disconnect(
        QStringLiteral("org.freedesktop.portal.Desktop"), m_requestPath,
        QStringLiteral("org.freedesktop.portal.Request"), QStringLiteral("Response"),
        this, SLOT(onResponse(uint, QVariantMap)));

    // 0 is success, 1 is the user closing the dialog, 2 is another error.
    if (response != 0)
        return;

    const QStringList uris = results.value(QStringLiteral("uris")).toStringList();
    if (uris.isEmpty())
        return;

    const QUrl url(uris.first());
    if (url.isLocalFile())
        emit picked(url.toLocalFile());
}
