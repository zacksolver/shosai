#pragma once

#include <QFileSystemWatcher>
#include <QHash>
#include <QObject>
#include <QProcess>
#include <QTimer>

// Follows the Omarchy theme live: a switch rewrites colors.toml, and every
// colour in the window is re-read from it, so the app never keeps its own look.
class Theme : public QObject
{
    Q_OBJECT
    Q_PROPERTY(QString accent READ accent NOTIFY changed)
    Q_PROPERTY(QString accentForeground READ accentForeground NOTIFY changed)
    Q_PROPERTY(QString background READ background NOTIFY changed)
    Q_PROPERTY(QString darkerBackground READ darkerBackground NOTIFY changed)
    Q_PROPERTY(QString lighterBackground READ lighterBackground NOTIFY changed)
    Q_PROPERTY(QString foreground READ foreground NOTIFY changed)
    Q_PROPERTY(QString muted READ muted NOTIFY changed)
    Q_PROPERTY(QString selection READ selection NOTIFY changed)
    Q_PROPERTY(QString danger READ danger NOTIFY changed)
    Q_PROPERTY(QString warning READ warning NOTIFY changed)
    Q_PROPERTY(int radius READ radius NOTIFY changed)
    Q_PROPERTY(bool light READ isLight NOTIFY changed)

public:
    explicit Theme(const QString &currentDirectory = {}, QObject *parent = nullptr, const QString &hyprctl = {});
    ~Theme() override;

    QString accent() const { return m_colors.value(QStringLiteral("accent"), QStringLiteral("#FFD60A")); }
    QString accentForeground() const;
    QString background() const { return m_colors.value(QStringLiteral("background"), QStringLiteral("#1d2021")); }
    QString darkerBackground() const { return m_colors.value(QStringLiteral("darker_background"), QStringLiteral("#141617")); }
    QString lighterBackground() const { return m_colors.value(QStringLiteral("lighter_background"), QStringLiteral("#282c2c")); }
    QString foreground() const { return m_colors.value(QStringLiteral("foreground"), QStringLiteral("#d4be98")); }
    QString muted() const { return m_colors.value(QStringLiteral("muted"), QStringLiteral("#7c7f74")); }
    QString selection() const { return m_colors.value(QStringLiteral("selection"), QStringLiteral("#32302f")); }
    QString warning() const { return m_colors.value(QStringLiteral("yellow"), accent()); }
    QString danger() const { return m_colors.value(QStringLiteral("red"), QStringLiteral("#e06c75")); }
    int radius() const { return m_radius; }

    // Any colour from colors.toml by key (red, green, blue, …), or fallback
    // when the theme does not define it. The syntax highlighter reads these.
    Q_INVOKABLE QString value(const QString &key, const QString &fallback = {}) const
    {
        return m_colors.value(key, fallback);
    }
    bool isLight() const;

    static QHash<QString, QString> readColors(const QString &path);

signals:
    void changed();

private:
    void reload();
    void refreshRounding();

    QString m_directory;
    QHash<QString, QString> m_colors;
    QFileSystemWatcher m_watcher;
    QTimer m_debounce;
    QString m_hyprctl;
    int m_radius = 0;
    QProcess m_roundingProcess;
    QTimer m_roundingPoll, m_roundingTimeout;
};
