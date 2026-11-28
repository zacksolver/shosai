// notepad — read and reshape text files too large for an editor to open.

#include <QElapsedTimer>
#include <QFileInfo>
#include <QJsonDocument>
#include <QJsonObject>
#include <QTextStream>
#include <QGuiApplication>
#include <QIcon>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQuickStyle>
#include <QQuickWindow>
#include <QTimer>
#include <QUrl>

#include "backend.h"
#include "lineindex.h"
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
// what it costs without a display: notepad --stats <file>.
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
    app.setApplicationName("notepad");
    app.setApplicationVersion("0.1.0");

    // Matches the window to notepad.desktop, so the compositor (Wayland app_id)
    // and the launcher pick up the installed icon.
    app.setDesktopFileName("notepad");
    app.setWindowIcon(QIcon::fromTheme("notepad"));

    if (wantsStats(argc, argv)) {
        const QStringList arguments = app.arguments();
        const int at = arguments.indexOf(QStringLiteral("--stats"));
        return runStats(at + 1 < arguments.size() ? arguments.at(at + 1) : QString());
    }

    QQuickStyle::setStyle("Material");

    Translator translator;
    app.installTranslator(&translator);

    Theme theme;
    Backend backend;

    QQmlApplicationEngine engine;
    QObject::connect(&translator, &Translator::changed, &engine, &QQmlEngine::retranslate);
    engine.rootContext()->setContextProperty("translator", &translator);
    engine.rootContext()->setContextProperty("theme", &theme);
    engine.rootContext()->setContextProperty("backend", &backend);
    engine.rootContext()->setContextProperty("lineModel", backend.model());
    engine.load(QUrl("qrc:/Main.qml"));
    if (engine.rootObjects().isEmpty())
        return 1;

    const QStringList arguments = app.arguments();

    // A screenshot without a display, for the README and for checking the
    // layout against the theme from a script.
    const int shotIndex = arguments.indexOf(QStringLiteral("--screenshot"));
    if (shotIndex >= 0) {
        const QString target = shotIndex + 1 < arguments.size()
            ? arguments.at(shotIndex + 1) : QStringLiteral("notepad.png");
        // Waits for the file to finish indexing, so a screenshot of a huge file
        // shows its lines and not a progress bar.
        auto *timer = new QTimer(&app);
        timer->setInterval(200);
        QElapsedTimer waited;
        waited.start();
        QObject::connect(timer, &QTimer::timeout, &app, [&engine, &backend, target, timer, waited] {
            if (backend.busy() && waited.elapsed() < 120000)
                return;
            timer->stop();
            if (auto *window = qobject_cast<QQuickWindow *>(engine.rootObjects().constFirst()))
                window->grabWindow().save(target);
            QCoreApplication::quit();
        });
        timer->start();
    }

    for (int i = 1; i < arguments.size(); ++i) {
        const QString candidate = arguments.at(i);
        if (candidate.startsWith(QLatin1Char('-')))
            continue;
        if (QFileInfo::exists(candidate)) {
            backend.openFile(candidate);
            break;
        }
    }

    return app.exec();
}
