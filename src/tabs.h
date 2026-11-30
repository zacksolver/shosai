#pragma once

#include <QAbstractListModel>
#include <QList>
#include <QStringList>

class Backend;
class QQuickTextDocument;

// The open files of one window. Each tab is a Backend that owns its QTextDocument; the window keeps
// one editor per tab (a Repeater over this model, role "tab"), so switching tabs never lays out a
// document again, and every tab keeps its own undo history, bookmarks, cursor and unsaved state.
class Tabs : public QAbstractListModel
{
    Q_OBJECT
    Q_PROPERTY(QList<QObject *> items READ items NOTIFY itemsChanged)
    Q_PROPERTY(int count READ count NOTIFY itemsChanged)
    Q_PROPERTY(int currentIndex READ currentIndex WRITE setCurrentIndex NOTIFY currentChanged)
    Q_PROPERTY(QObject *current READ current NOTIFY currentChanged)
    // Colours for every tab's syntax highlighter (each tab keeps its own, already coloured).
    Q_PROPERTY(QObject *theme READ theme WRITE setTheme NOTIFY themeChanged)
    Q_PROPERTY(bool vivid READ vivid WRITE setVivid NOTIFY vividChanged)
    // Every tab saves by itself a second after the last edit.
    Q_PROPERTY(bool autoSave READ autoSave WRITE setAutoSave NOTIFY autoSaveChanged)

public:
    enum Roles { TabRole = Qt::UserRole + 1 };
    explicit Tabs(QObject *parent = nullptr);

    int rowCount(const QModelIndex &parent = {}) const override;
    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;

    QList<QObject *> items() const;
    int count() const { return int(m_tabs.size()); }
    int currentIndex() const { return m_current; }
    void setCurrentIndex(int index);
    QObject *current() const;
    Backend *currentBackend() const;
    Backend *at(int index) const;
    QObject *theme() const { return m_theme; }
    void setTheme(QObject *theme);
    bool vivid() const { return m_vivid; }
    void setVivid(bool vivid);
    bool autoSave() const { return m_autoSave; }
    void setAutoSave(bool on);
    // Where new files go when no open tab has a file (main: the folder Shosai was started in).
    void setDefaultFolder(const QString &folder) { m_defaultFolder = folder; }

    // "New text file.txt", else "New text file 2.txt", "... 3.txt": the first name not taken in folder.
    static QString freeNewFilePath(const QString &folder);
    // The folder new files go in: the current tab's file's folder, else the nearest tab with a file,
    // else the default folder, else ~/Documents.
    Q_INVOKABLE QString newFileFolder() const;
    // Creates an empty "New text file.txt" in newFileFolder() and opens it (in the current tab when
    // that one is blank). When the file cannot be created: an untitled tab saying why. Returns its index.
    Q_INVOKABLE int newFile();
    // Saves every tab with unsaved changes; true when none is left unsaved.
    Q_INVOKABLE bool saveAll();

    // A new untitled tab after the current one; it becomes current. Returns its index.
    Q_INVOKABLE int newTab();
    // Opens each file: a file already open switches to its tab, a blank untitled current tab is
    // reused, anything else gets a new tab. The last one opened becomes current.
    Q_INVOKABLE void openPaths(const QStringList &paths);
    // Removes the tab without asking (the window asks about unsaved text first). The last tab is
    // never removed: it is replaced by a blank untitled one.
    Q_INVOKABLE void closeTab(int index);
    Q_INVOKABLE int indexOfPath(const QString &path) const;
    Q_INVOKABLE int firstModified() const;
    // Gives a tab's editor that tab's document (once, when the editor is made).
    Q_INVOKABLE void attach(QQuickTextDocument *view, QObject *tab) const;

signals:
    void itemsChanged();
    // Emitted after the current tab changed; the window then attaches and restores its view.
    void currentChanged();
    void themeChanged();
    void vividChanged();
    void autoSaveChanged();

private:
    Backend *makeTab();
    void retire(Backend *backend);

    QList<Backend *> m_tabs;
    int m_current = -1;
    QObject *m_theme = nullptr;
    bool m_vivid = true;
    bool m_autoSave = false;
    QString m_defaultFolder;
};
