QT += core gui qml quick quickcontrols2 concurrent dbus

CONFIG += c++17 release
TARGET = notepad
TEMPLATE = app

HEADERS += \
    src/backend.h \
    src/fileops.h \
    src/lineindex.h \
    src/portalfilepicker.h \
    src/textmodel.h \
    src/theme.h \
    src/translator.h

SOURCES += \
    src/backend.cpp \
    src/fileops.cpp \
    src/lineindex.cpp \
    src/main.cpp \
    src/portalfilepicker.cpp \
    src/textmodel.cpp \
    src/theme.cpp \
    src/translator.cpp

RESOURCES += src/resources.qrc
