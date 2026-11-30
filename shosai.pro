QT += core gui qml quick quickcontrols2 concurrent dbus network

CONFIG += c++17 release
TARGET = shosai
TEMPLATE = app

HEADERS += \
    src/backend.h \
    src/bookmarks.h \
    src/fileops.h \
    src/lineindex.h \
    src/linenumbers.h \
    src/linetools.h \
    src/markdownrenderer.h \
    src/markdownview.h \
    src/overviewrail.h \
    src/portalfilepicker.h \
    src/syntaxhighlighter.h \
    src/singleinstance.h \
    src/tabs.h \
    src/textmodel.h \
    src/theme.h \
    src/translator.h

SOURCES += \
    src/backend.cpp \
    src/bookmarks.cpp \
    src/fileops.cpp \
    src/lineindex.cpp \
    src/linenumbers.cpp \
    src/linetools.cpp \
    src/markdownrenderer.cpp \
    src/markdownview.cpp \
    src/overviewrail.cpp \
    src/main.cpp \
    src/portalfilepicker.cpp \
    src/syntaxhighlighter.cpp \
    src/singleinstance.cpp \
    src/tabs.cpp \
    src/textmodel.cpp \
    src/theme.cpp \
    src/translator.cpp

RESOURCES += src/resources.qrc
