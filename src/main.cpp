// shosai — a text editor with syntax colours and a Markdown preview, which also
// reads and reshapes text files too large for an editor to open.

#include <QDir>
#include <QElapsedTimer>
#include <QFileInfo>
#include <QJsonDocument>
#include <QJsonObject>
#include <QTextStream>
#include <QFontDatabase>
#include <QGuiApplication>
#include <QIcon>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QtQml>
#include <QQuickStyle>
#include <QQuickWindow>
#include <QTimer>
#include <QUrl>

#include "backend.h"
#include "singleinstance.h"
#include "tabs.h"
#include "lineindex.h"
#include "linenumbers.h"
#include "markdownview.h"
#include "syntaxhighlighter.h"
#include "theme.h"
#include "translator.h"

namespace {

bool wantsStats(int argc, char *argv[])
{
    for (int i = 1; i < argc; ++i)
        if (qstrcmp(argv[i], "--stats") == 0)
            return true;
    return false;
}

// Reading and reshaping a 20 GB file is the whole point, so the app can report
// what it costs without a display: shosai --stats <file>.
int runStats(const QString &path)
{
    LineIndex index;
    QElapsedTimer timer;
    timer.start();
    if (!index.build(path, nullptr)) {
        QTextStream(stderr) << "cannot read " << path << "\n";
        return 1;
    }

    qint64 peak = 0;
    QFile status(QStringLiteral("/proc/self/status"));
    if (status.open(QIODevice::ReadOnly)) {
        for (const QByteArray &line : status.readAll().split('\n'))
            if (line.startsWith("VmHWM:"))
                peak = line.mid(6).trimmed().split(' ').value(0).toLongLong();
    }

    QJsonObject object;
    object.insert(QStringLiteral("file"), path);
    object.insert(QStringLiteral("bytes"), double(index.size()));
    object.insert(QStringLiteral("lines"), double(index.lineCount()));
    object.insert(QStringLiteral("seconds"), double(timer.elapsed()) / 1000.0);
    object.insert(QStringLiteral("peakRssMb"), double(peak) / 1024.0);
    QTextStream(stdout) << QJsonDocument(object).toJson(QJsonDocument::Compact) << "\n";
    return 0;
}

} // namespace

int main(int argc, char *argv[])
{
    // The statistics command needs no display at all.
    if (wantsStats(argc, argv))
        qputenv("QT_QPA_PLATFORM", "offscreen");

    QGuiApplication app(argc, argv);
    app.setApplicationName("shosai");
    app.setOrganizationName("shosai");
    app.setApplicationVersion("0.2.0");

    // Matches the window to shosai.desktop, so the compositor (Wayland app_id)
    // and the launcher pick up the installed icon.
    app.setDesktopFileName("shosai");
    app.setWindowIcon(QIcon::fromTheme("shosai"));

    if (wantsStats(argc, argv)) {
        const QStringList arguments = app.arguments();
        const int at = arguments.indexOf(QStringLiteral("--stats"));
        return runStats(at + 1 < arguments.size() ? arguments.at(at + 1) : QString());
    }

    // Files named on the command line (the file manager passes several with %F).
    const QStringList arguments = app.arguments();
    const int shotIndex = arguments.indexOf(QStringLiteral("--screenshot"));
    QStringList files;
    for (int i = 1; i < arguments.size(); ++i) {
        const QString candidate = arguments.at(i);
        if (candidate.startsWith(QLatin1Char('-')) || (shotIndex >= 0 && i == shotIndex + 1))
            continue;
        files.append(candidate);
    }

    // One window per workspace: a Shosai window already on this workspace takes the files as tabs
    // (or is just focused), and this process ends. Anything failing falls through to a new window.
    SingleInstance single;
    if (shotIndex < 0 && single.forward(files))
        return 0;

    // The Readout faces, built in (SIL Open Font License, src/fonts/*-OFL.txt): Anybody for the
    // window's labels, Azeret Mono for the text.
    QFontDatabase::addApplicationFont(QStringLiteral(":/fonts/Anybody.ttf"));
    QFontDatabase::addApplicationFont(QStringLiteral(":/fonts/AzeretMono.ttf"));
    QFont uiFont(QStringLiteral("Anybody"));
    uiFont.setVariableAxis(QFont::Tag("wdth"), 85);   // Readout's condensed labels
    uiFont.setPixelSize(14);
    uiFont.setFeature(QFont::Tag("liga"), 0);   // "C++" and "fi" stay as typed
    uiFont.setFeature(QFont::Tag("calt"), 0);
    QGuiApplication::setFont(uiFont);

    QQuickStyle::setStyle("Material");

    // An alpha channel on the window, so the background can be see-through
    // and the compositor (Hyprland) can blur what is behind it.
    QQuickWindow::setDefaultAlphaBuffer(true);

    qmlRegisterType<SyntaxHighlighter>("Shosai", 1, 0, "SyntaxHighlighter");
    qmlRegisterType<LineNumbers>("Shosai", 1, 0, "LineNumbers");
    qmlRegisterType<MarkdownView>("Shosai", 1, 0, "MarkdownView");

    Translator translator;
    app.installTranslator(&translator);

    Theme theme;
    Tabs tabs;
    // Started from a terminal in a folder: new files go there. From the launcher (home or /): ~/Documents.
    if (QDir::currentPath() != QDir::homePath() && QDir::currentPath() != QDir::rootPath())
        tabs.setDefaultFolder(QDir::currentPath());

    QQmlApplicationEngine engine;
    QObject::connect(&translator, &Translator::changed, &engine, &QQmlEngine::retranslate);
    engine.rootContext()->setContextProperty("translator", &translator);
    engine.rootContext()->setContextProperty("theme", &theme);
    engine.rootContext()->setContextProperty("tabs", &tabs);
    engine.load(QUrl("qrc:/Main.qml"));
    if (engine.rootObjects().isEmpty())
        return 1;

    // A screenshot without a display, for the README and for checking the
    // layout against the theme from a script.
    if (shotIndex >= 0) {
        const QString target = shotIndex + 1 < arguments.size()
            ? arguments.at(shotIndex + 1) : QStringLiteral("shosai.png");
        // Waits for the file to finish indexing, so a screenshot of a huge file
        // shows its lines and not a progress bar.
        auto *timer = new QTimer(&app);
        timer->setInterval(200);
        QElapsedTimer waited;
        waited.start();
        QObject::connect(timer, &QTimer::timeout, &app, [&engine, &tabs, target, timer, waited] {
            // Give the editor and the Markdown preview a moment to lay out.
            if ((tabs.currentBackend()->busy() && waited.elapsed() < 120000) || waited.elapsed() < 1500)
                return;
            timer->stop();
            if (auto *window = qobject_cast<QQuickWindow *>(engine.rootObjects().constFirst()))
                window->grabWindow().save(target);
            QCoreApplication::quit();
        });
        timer->start();
    }

    tabs.openPaths(files);

    if (shotIndex < 0) {
        single.listen();
        QObject::connect(&single, &SingleInstance::openRequested, &tabs, [&tabs, &engine](const QStringList &paths) {
            tabs.openPaths(paths);
            if (auto *window = qobject_cast<QQuickWindow *>(engine.rootObjects().constFirst())) {
                window->raise();
                window->requestActivate();
            }
        });
    }

    return app.exec();
}
