QT += core gui quick testlib
CONFIG += c++17 testcase
TARGET = overviewrail_tests
TEMPLATE = app

INCLUDEPATH += ../src

HEADERS += ../src/overviewrail.h ../src/bookmarks.h
SOURCES += overviewrail_tests.cpp ../src/overviewrail.cpp ../src/bookmarks.cpp
