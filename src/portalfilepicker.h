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
    // The desktop's "Save as" dialog, starting with suggestedName in folder.
    Q_INVOKABLE void save(const QString &suggestedName, const QString &folder);

signals:
    void picked(const QString &path);
    void savePicked(const QString &path);
    void failed(const QString &message);
    void saveFailed(const QString &message);

private slots:
    void onResponse(uint response, const QVariantMap &results);

private:
    void request(const QString &method, const QString &title, QVariantMap options);

    bool m_pending = false;
    bool m_saving = false;
    QString m_requestPath;
};
