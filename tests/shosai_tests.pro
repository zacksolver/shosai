QT += core gui qml quick quickcontrols2 testlib dbus concurrent network
CONFIG += c++17 testcase
TARGET = shosai_tests
TEMPLATE = app

INCLUDEPATH += ../src

HEADERS += \
    ../src/backend.h \
    ../src/bookmarks.h \
    ../src/fileops.h \
    ../src/lineindex.h \
    ../src/linenumbers.h \
    ../src/linetools.h \
    ../src/markdownrenderer.h \
    ../src/markdownview.h \
    ../src/overviewrail.h \
    ../src/portalfilepicker.h \
    ../src/syntaxhighlighter.h \
    ../src/singleinstance.h \
    ../src/tabs.h \
    ../src/textmodel.h \
    ../src/theme.h \
    ../src/translator.h

SOURCES += \
    shosai_tests.cpp \
    ../src/backend.cpp \
    ../src/bookmarks.cpp \
    ../src/fileops.cpp \
    ../src/lineindex.cpp \
    ../src/linenumbers.cpp \
    ../src/linetools.cpp \
    ../src/markdownrenderer.cpp \
    ../src/markdownview.cpp \
    ../src/overviewrail.cpp \
    ../src/portalfilepicker.cpp \
    ../src/syntaxhighlighter.cpp \
    ../src/singleinstance.cpp \
    ../src/tabs.cpp \
    ../src/textmodel.cpp \
    ../src/theme.cpp \
    ../src/translator.cpp

RESOURCES += ../src/resources.qrc
