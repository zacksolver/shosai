QT += core gui quick quickcontrols2 testlib dbus concurrent
CONFIG += c++17 testcase
TARGET = notepad_tests
TEMPLATE = app

INCLUDEPATH += ../src

HEADERS += \
    ../src/backend.h \
    ../src/fileops.h \
    ../src/lineindex.h \
    ../src/portalfilepicker.h \
    ../src/textmodel.h \
    ../src/theme.h \
    ../src/translator.h

SOURCES += \
    notepad_tests.cpp \
    ../src/backend.cpp \
    ../src/fileops.cpp \
    ../src/lineindex.cpp \
    ../src/portalfilepicker.cpp \
    ../src/textmodel.cpp \
    ../src/theme.cpp \
    ../src/translator.cpp
