#include "tabs.h"

#include "backend.h"
#include "syntaxhighlighter.h"

#include <QFileInfo>
#include <QQuickTextDocument>
#include <QTextDocument>
#include <QTextOption>

Tabs::Tabs(QObject *parent)
    : QAbstractListModel(parent)
{
    m_tabs.append(makeTab());
    m_current = 0;
}

Backend *Tabs::makeTab()
{
    auto *backend = new Backend(this);
    backend->syntaxHighlighter()->setTheme(m_theme);
    backend->syntaxHighlighter()->setVivid(m_vivid);
    connect(backend, &Backend::fileChosen, this, [this](const QString &path) { openPaths({path}); });
    return backend;
}

void Tabs::setTheme(QObject *theme)
{
    if (m_theme == theme)
        return;
    m_theme = theme;
    for (Backend *backend : m_tabs)
        backend->syntaxHighlighter()->setTheme(theme);
    emit themeChanged();
}

void Tabs::setVivid(bool vivid)
{
    if (m_vivid == vivid)
        return;
    m_vivid = vivid;
    for (Backend *backend : m_tabs)
        backend->syntaxHighlighter()->setVivid(vivid);
    emit vividChanged();
}

int Tabs::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : int(m_tabs.size());
}

QVariant Tabs::data(const QModelIndex &index, int role) const
{
    if (role != TabRole || index.row() < 0 || index.row() >= m_tabs.size())
        return {};
    return QVariant::fromValue<QObject *>(m_tabs.at(index.row()));
}

QHash<int, QByteArray> Tabs::roleNames() const
{
    return {{TabRole, "tab"}};
}

QList<QObject *> Tabs::items() const
{
    QList<QObject *> list;
    list.reserve(m_tabs.size());
    for (Backend *backend : m_tabs)
        list.append(backend);
    return list;
}

void Tabs::setCurrentIndex(int index)
{
    if (index < 0 || index >= m_tabs.size() || index == m_current)
        return;
    m_current = index;
    emit currentChanged();
}

QObject *Tabs::current() const
{
    return currentBackend();
}

Backend *Tabs::currentBackend() const
{
    return at(m_current);
}

Backend *Tabs::at(int index) const
{
    return index >= 0 && index < m_tabs.size() ? m_tabs.at(index) : nullptr;
}

int Tabs::newTab()
{
    const int index = m_current + 1;
    beginInsertRows({}, index, index);
    m_tabs.insert(index, makeTab());
    endInsertRows();
    emit itemsChanged();
    m_current = index;
    emit currentChanged();
    return index;
}

void Tabs::openPaths(const QStringList &paths)
{
    for (const QString &path : paths) {
        const QFileInfo info(path);
        const QString absolute = info.absoluteFilePath();
        if (!info.isFile()) {
            // Say so in the current tab instead of adding an empty one.
            if (currentBackend())
                currentBackend()->openFile(absolute);
            continue;
        }
        const int open = indexOfPath(absolute);
        if (open >= 0) {
            setCurrentIndex(open);
            continue;
        }
        if (!currentBackend() || !currentBackend()->isBlank())
            newTab();
        currentBackend()->openFile(absolute);
    }
}

void Tabs::closeTab(int index)
{
    if (index < 0 || index >= m_tabs.size())
        return;
    if (m_tabs.size() == 1) {
        // Keep the window: a blank tab takes the last one's place.
        newTab();
        index = 0;
    }
    const bool wasCurrent = index == m_current;
    beginRemoveRows({}, index, index);
    Backend *old = m_tabs.takeAt(index);
    if (index < m_current || (wasCurrent && m_current >= m_tabs.size()))
        --m_current;
    endRemoveRows();
    emit itemsChanged();
    if (wasCurrent || index <= m_current)
        emit currentChanged();
    // After the row is gone: its editor is released before the document it shows.
    retire(old);
}

void Tabs::retire(Backend *backend)
{
    // A worker thread may still be indexing or searching for this tab: stop it, and delete the
    // tab only once it has finished.
    backend->cancel();
    if (!backend->busy() && !backend->finding()) {
        backend->deleteLater();
        return;
    }
    auto check = [backend] {
        if (!backend->busy() && !backend->finding())
            backend->deleteLater();
    };
    connect(backend, &Backend::busyChanged, backend, check);
    connect(backend, &Backend::findingChanged, backend, check);
}

int Tabs::indexOfPath(const QString &path) const
{
    if (path.isEmpty())
        return -1;
    const QString absolute = QFileInfo(path).absoluteFilePath();
    for (int i = 0; i < m_tabs.size(); ++i)
        if (m_tabs.at(i)->filePath() == absolute)
            return i;
    return -1;
}

int Tabs::firstModified() const
{
    for (int i = 0; i < m_tabs.size(); ++i)
        if (m_tabs.at(i)->modified())
            return i;
    return -1;
}

void Tabs::attach(QQuickTextDocument *view, QObject *tab) const
{
    auto *backend = qobject_cast<Backend *>(tab);
    if (!view || !backend)
        return;
    QTextDocument *shown = view->textDocument();
    QTextDocument *next = backend->document();
    if (shown == next)
        return;
    // Changing the font or options, or handing the document to the editor, flags it as modified;
    // the tab's unsaved state must not change because an editor was made for it.
    const bool wasModified = next->isModified();
    // The editor set its font, margin and wrap/tab options on the document it had; carry them over.
    if (shown) {
        next->setDefaultFont(shown->defaultFont());
        next->setDocumentMargin(shown->documentMargin());
        next->setDefaultTextOption(shown->defaultTextOption());
        next->setUseDesignMetrics(shown->useDesignMetrics());
    }
    view->setTextDocument(next);
    // The highlighter must hear about edits after the editor does (Qt delivers contentsChange in
    // connection order; the other way round the editor keeps drawing text that is gone).
    backend->syntaxHighlighter()->setPlainDocument(nullptr);
    backend->syntaxHighlighter()->setPlainDocument(next);
    next->setModified(wasModified);
}
