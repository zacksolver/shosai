QT += core network testlib
CONFIG += c++17 testcase
TARGET = singleinstance_tests
TEMPLATE = app

INCLUDEPATH += ../src

HEADERS += ../src/singleinstance.h
SOURCES += singleinstance_tests.cpp ../src/singleinstance.cpp
