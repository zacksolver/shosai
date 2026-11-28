#pragma once

#include <QObject>
#include <QVariantMap>

// Opens the desktop's own file chooser over xdg-desktop-portal, so the dialog
// looks like the rest of the desktop instead of a Qt window.
class PortalFilePicker : public QObject
{
    Q_OBJECT

public:
    explicit PortalFilePicker(QObject *parent = nullptr);

    Q_INVOKABLE void open();

signals:
    void picked(const QString &path);
    void failed(const QString &message);

private slots:
    void onResponse(uint response, const QVariantMap &results);

private:
    bool m_pending = false;
    QString m_requestPath;
};
