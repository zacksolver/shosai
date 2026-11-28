import QtQuick
import QtQuick.Controls
import QtQuick.Controls.Material
import QtQuick.Layouts

ApplicationWindow {
    id: win
    width: 1180
    height: 780
    minimumWidth: 780
    minimumHeight: 520
    visible: true
    color: theme.background
    title: backend.hasFile ? backend.fileName + " — Notepad" : "Notepad"

    Material.theme: Material.Dark
    Material.accent: theme.accent
    Material.roundedScale: theme.radius

    property string monoFamily: "JetBrainsMono Nerd Font"
    property int rowHeight: 22

    property int currentLine: 0
    property real hOffset: 0

    property bool findOpen: false
    property bool resultsOpen: false
    property bool helpOpen: false
    property bool confirmCutOpen: false
    property bool goToOpen: false
    property bool caseSensitive: false
    property bool wholeWord: false

    // The gutter is measured from the widest number the file can produce, so it
    // never jumps while scrolling and always fits "1,000,000".
    property string gutterSample: {
        var digits = Math.max(3, String(Math.max(1, backend.lineCount)).length)
        var commas = Math.floor((digits - 1) / 3)
        return "0".repeat(digits + commas)
    }

    TextMetrics {
        id: gutterMetrics
        font.family: win.monoFamily
        font.pixelSize: 13
        text: win.gutterSample
    }

    property int gutterWidth: Math.max(58, gutterMetrics.width + 30)

    component FlatButton: Rectangle {
        id: button
        property string label: ""
        property bool primary: false
        property bool active: true
        signal clicked()

        implicitWidth: buttonText.implicitWidth + 22
        implicitHeight: 30
        radius: Math.min(6, theme.radius)
        color: !button.active ? "transparent"
             : button.primary ? theme.accent
             : pointer.containsMouse ? theme.lighterBackground
             : theme.darkerBackground
        border.width: button.primary ? 0 : 1
        border.color: theme.lighterBackground
        opacity: button.active ? 1 : 0.35

        Text {
            id: buttonText
            anchors.centerIn: parent
            text: button.label
            color: button.primary ? theme.accentForeground : theme.foreground
            font.family: win.monoFamily
            font.pixelSize: 12
        }

        MouseArea {
            id: pointer
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: if (button.active) button.clicked()
        }
    }

    function openFind() {
        win.findOpen = true
        findField.forceActiveFocus()
        findField.selectAll()
    }

    function runFind() {
        if (!backend.hasFile || findField.text.length === 0)
            return
        win.resultsOpen = true
        backend.find(findField.text, win.caseSensitive, win.wholeWord)
    }

    function revealLine(line) {
        if (line < 0)
            return
        win.currentLine = line
        list.positionViewAtIndex(line, ListView.Center)
    }

    Shortcut { sequence: "Ctrl+O"; onActivated: backend.openWithPicker() }
    Shortcut { sequence: "Ctrl+F"; onActivated: win.openFind() }
    Shortcut { sequence: "Ctrl+B"; enabled: !findField.activeFocus; onActivated: backend.toggleMark(win.currentLine) }
    Shortcut { sequence: "Ctrl+Shift+B"; onActivated: backend.markAllMatches() }
    Shortcut { sequence: "Ctrl+G"; onActivated: win.goToOpen = true }
    Shortcut { sequence: "Ctrl+Shift+A"; onActivated: backend.sortLines(false) }
    Shortcut { sequence: "Ctrl+Shift+E"; onActivated: backend.sortLines(true) }
    Shortcut { sequence: "Ctrl+Shift+D"; onActivated: backend.removeDuplicates() }
    Shortcut { sequence: "Ctrl+Q"; onActivated: Qt.quit() }
    Shortcut {
        sequence: "Escape"
        onActivated: {
            win.findOpen = false
            win.helpOpen = false
            win.goToOpen = false
            win.confirmCutOpen = false
        }
    }

    Connections {
        target: backend
        function onRequestGoToLine(line) { win.revealLine(line) }
    }

    header: Rectangle {
        height: 46
        color: theme.darkerBackground

        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 10
            anchors.rightMargin: 10
            spacing: 7

            FlatButton {
                label: qsTr("Open")
                primary: true
                onClicked: backend.openWithPicker()
            }
            FlatButton {
                label: qsTr("Sort A→Z")
                active: backend.hasFile && !backend.busy
                onClicked: backend.sortLines(false)
            }
            FlatButton {
                label: qsTr("Sort Z→A")
                active: backend.hasFile && !backend.busy
                onClicked: backend.sortLines(true)
            }
            FlatButton {
                label: qsTr("Remove duplicates")
                active: backend.hasFile && !backend.busy
                onClicked: backend.removeDuplicates()
            }
            FlatButton {
                label: qsTr("Find")
                active: backend.hasFile
                onClicked: win.openFind()
            }

            Item { Layout.fillWidth: true }

            Text {
                text: backend.hasFile ? backend.fileDetails : qsTr("No file open")
                color: theme.muted
                font.family: win.monoFamily
                font.pixelSize: 11
            }

            FlatButton {
                label: "?"
                onClicked: win.helpOpen = true
            }
        }
    }

    // Find bar
    Rectangle {
        id: findBar
        visible: win.findOpen
        height: visible ? 46 : 0
        color: theme.darkerBackground

        RowLayout {
            anchors.fill: parent
            anchors.leftMargin: 10
            anchors.rightMargin: 10
            spacing: 7

            TextField {
                id: findField
                Layout.fillWidth: true
                Layout.maximumWidth: 460
                placeholderText: qsTr("Find in the file…")
                font.family: win.monoFamily
                font.pixelSize: 13
                selectByMouse: true
                onAccepted: win.runFind()
                Keys.onEscapePressed: {
                    win.findOpen = false
                    editorArea.forceActiveFocus()
                }
            }

            FlatButton {
                label: win.caseSensitive ? "Aa" : "aa"
                primary: win.caseSensitive
                onClicked: win.caseSensitive = !win.caseSensitive
            }
            FlatButton {
                label: "ab|"
                primary: win.wholeWord
                onClicked: win.wholeWord = !win.wholeWord
            }
            FlatButton {
                label: qsTr("Find")
                active: backend.hasFile && !backend.finding
                onClicked: win.runFind()
            }
            FlatButton {
                label: qsTr("Mark all matches")
                active: backend.matchCount > 0
                onClicked: backend.markAllMatches()
            }

            Text {
                text: backend.finding ? qsTr("Searching…")
                    : backend.totalMatches > 0
                        ? qsTr("%1 matches").arg(backend.totalMatches.toLocaleString(Qt.locale("en_US")))
                        : ""
                color: theme.muted
                font.family: win.monoFamily
                font.pixelSize: 11
            }

            Item { Layout.fillWidth: true }

            FlatButton {
                label: qsTr("Results")
                primary: win.resultsOpen
                onClicked: win.resultsOpen = !win.resultsOpen
            }
        }
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        RowLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 0

            // The text itself
            Item {
                id: editorArea
                Layout.fillWidth: true
                Layout.fillHeight: true
                focus: true
                clip: true

                Keys.onPressed: (event) => {
                    switch (event.key) {
                    case Qt.Key_Up:
                        win.revealLine(Math.max(0, win.currentLine - 1))
                        event.accepted = true
                        break
                    case Qt.Key_Down:
                        win.revealLine(Math.min(backend.lineCount - 1, win.currentLine + 1))
                        event.accepted = true
                        break
                    case Qt.Key_PageUp:
                        win.revealLine(Math.max(0, win.currentLine - 20))
                        event.accepted = true
                        break
                    case Qt.Key_PageDown:
                        win.revealLine(Math.min(backend.lineCount - 1, win.currentLine + 20))
                        event.accepted = true
                        break
                    case Qt.Key_Home:
                        win.revealLine(0)
                        event.accepted = true
                        break
                    case Qt.Key_End:
                        win.revealLine(backend.lineCount - 1)
                        event.accepted = true
                        break
                    }
                }

                // The gutter runs the whole height, so it does not stop at the
                // last line of a short file.
                Rectangle {
                    width: win.gutterWidth
                    height: parent.height
                    color: theme.darkerBackground
                }

                Rectangle {
                    x: win.gutterWidth
                    width: 1
                    height: parent.height
                    color: theme.lighterBackground
                }

                ListView {
                    id: list
                    anchors.fill: parent
                    model: lineModel
                    cacheBuffer: 2400
                    reuseItems: true
                    boundsBehavior: Flickable.StopAtBounds
                    focus: false
                    ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                    WheelHandler {
                        acceptedModifiers: Qt.ShiftModifier
                        onWheel: (event) => {
                            win.hOffset = Math.max(0, win.hOffset - event.angleDelta.y)
                        }
                    }

                    delegate: Item {
                        id: rowItem
                        width: list.width
                        height: win.rowHeight

                        Rectangle {
                            anchors.fill: parent
                            color: index === win.currentLine ? theme.selection : "transparent"
                        }

                        Rectangle {
                            width: win.gutterWidth
                            height: parent.height
                            color: theme.darkerBackground
                        }

                        Rectangle {
                            x: win.gutterWidth
                            width: 1
                            height: parent.height
                            color: theme.lighterBackground
                        }

                        Rectangle {
                            x: 5
                            y: (parent.height - 7) / 2
                            width: 7
                            height: 7
                            radius: 3.5
                            color: theme.accent
                            visible: model.marked
                        }

                        Text {
                            x: 0
                            width: win.gutterWidth - 12
                            height: parent.height
                            horizontalAlignment: Text.AlignRight
                            verticalAlignment: Text.AlignVCenter
                            text: model.number
                            color: index === win.currentLine ? theme.foreground : theme.muted
                            font.family: win.monoFamily
                            font.pixelSize: 13
                        }

                        Text {
                            x: win.gutterWidth + 10 - win.hOffset
                            height: parent.height
                            verticalAlignment: Text.AlignVCenter
                            text: model.text
                            color: theme.foreground
                            font.family: win.monoFamily
                            font.pixelSize: 13
                            textFormat: Text.PlainText
                        }

                        MouseArea {
                            anchors.fill: parent
                            onClicked: {
                                win.currentLine = index
                                editorArea.forceActiveFocus()
                            }
                        }
                    }
                }

                // Empty state
                Column {
                    visible: !backend.hasFile
                    anchors.centerIn: parent
                    spacing: 14

                    Text {
                        anchors.horizontalCenter: parent.horizontalCenter
                        text: qsTr("Drop a text file here")
                        color: theme.foreground
                        font.family: win.monoFamily
                        font.pixelSize: 20
                    }
                    Text {
                        anchors.horizontalCenter: parent.horizontalCenter
                        text: qsTr("10 GB and 20 GB files open in seconds, without loading them into memory.")
                        color: theme.muted
                        font.family: win.monoFamily
                        font.pixelSize: 12
                    }
                    FlatButton {
                        anchors.horizontalCenter: parent.horizontalCenter
                        label: qsTr("Open a file")
                        primary: true
                        onClicked: backend.openWithPicker()
                    }
                }

                DropArea {
                    anchors.fill: parent
                    onDropped: (drop) => {
                        if (!drop.hasUrls || drop.urls.length === 0)
                            return
                        var path = drop.urls[0].toString()
                        if (path.startsWith("file://"))
                            path = path.substring(7)
                        backend.openFile(decodeURIComponent(path))
                    }
                }
            }

            // Search results
            Rectangle {
                visible: win.resultsOpen
                Layout.preferredWidth: visible ? 340 : 0
                Layout.fillHeight: true
                color: theme.darkerBackground

                ColumnLayout {
                    anchors.fill: parent
                    spacing: 0

                    RowLayout {
                        Layout.fillWidth: true
                        Layout.margins: 8
                        Text {
                            text: backend.matchesTruncated
                                ? qsTr("First %1 of %2 matches").arg(backend.matchCount)
                                      .arg(backend.totalMatches.toLocaleString(Qt.locale("en_US")))
                                : qsTr("%1 matches").arg(backend.totalMatches.toLocaleString(Qt.locale("en_US")))
                            color: theme.muted
                            font.family: win.monoFamily
                            font.pixelSize: 11
                            Layout.fillWidth: true
                            elide: Text.ElideRight
                        }
                        FlatButton {
                            label: "×"
                            onClicked: win.resultsOpen = false
                        }
                    }

                    ListView {
                        id: resultList
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        model: backend.matchCount
                        clip: true
                        ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                        delegate: Item {
                            width: resultList.width
                            height: 34

                            Rectangle {
                                anchors.fill: parent
                                color: pointer.containsMouse ? theme.selection : "transparent"
                            }

                            Text {
                                x: 8
                                width: 70
                                height: parent.height
                                verticalAlignment: Text.AlignVCenter
                                text: backend.matchNumber(index).toLocaleString(Qt.locale("en_US"))
                                color: theme.accent
                                font.family: win.monoFamily
                                font.pixelSize: 11
                            }

                            Text {
                                x: 84
                                width: parent.width - 92
                                height: parent.height
                                verticalAlignment: Text.AlignVCenter
                                text: backend.matchText(index)
                                color: theme.foreground
                                elide: Text.ElideRight
                                font.family: win.monoFamily
                                font.pixelSize: 12
                            }

                            MouseArea {
                                id: pointer
                                anchors.fill: parent
                                hoverEnabled: true
                                onClicked: win.revealLine(backend.matchNumber(index) - 1)
                            }
                        }
                    }
                }
            }
        }

        // Status bar
        Rectangle {
            Layout.fillWidth: true
            height: 38
            color: theme.darkerBackground

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 10
                anchors.rightMargin: 10
                spacing: 7

                Text {
                    Layout.fillWidth: true
                    text: backend.error.length > 0 ? backend.error : backend.status
                    color: backend.error.length > 0 ? theme.danger : theme.muted
                    font.family: win.monoFamily
                    font.pixelSize: 11
                    elide: Text.ElideRight
                }

                Text {
                    visible: backend.markCount > 0
                    text: qsTr("%1 marked").arg(backend.markCount.toLocaleString(Qt.locale("en_US")))
                    color: theme.accent
                    font.family: win.monoFamily
                    font.pixelSize: 11
                }

                FlatButton {
                    label: qsTr("Copy marked")
                    active: backend.markCount > 0 && !backend.busy
                    onClicked: backend.copyMarked()
                }
                FlatButton {
                    label: qsTr("Cut marked")
                    active: backend.markCount > 0 && !backend.busy
                    onClicked: win.confirmCutOpen = true
                }
                FlatButton {
                    label: qsTr("Clear marks")
                    active: backend.markCount > 0 && !backend.busy
                    onClicked: backend.clearMarks()
                }
            }
        }
    }

    // Long-running work
    Rectangle {
        visible: backend.busy
        anchors.fill: parent
        color: Qt.rgba(0, 0, 0, 0.55)
        z: 10

        Rectangle {
            anchors.centerIn: parent
            width: 420
            height: 150
            radius: Math.min(8, theme.radius)
            color: theme.background
            border.width: 1
            border.color: theme.lighterBackground

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 18
                spacing: 12

                Text {
                    text: backend.progressText
                    color: theme.foreground
                    font.family: win.monoFamily
                    font.pixelSize: 14
                }

                ProgressBar {
                    Layout.fillWidth: true
                    from: 0
                    to: 1
                    value: backend.progress
                }

                Text {
                    text: qsTr("%1%").arg(Math.round(backend.progress * 100))
                    color: theme.muted
                    font.family: win.monoFamily
                    font.pixelSize: 11
                }

                Item { Layout.fillHeight: true }

                FlatButton {
                    label: qsTr("Cancel")
                    onClicked: backend.cancel()
                }
            }
        }
    }

    // Cut confirmation
    Rectangle {
        visible: win.confirmCutOpen
        anchors.fill: parent
        color: Qt.rgba(0, 0, 0, 0.55)
        z: 11

        Rectangle {
            anchors.centerIn: parent
            width: 470
            height: 190
            radius: Math.min(8, theme.radius)
            color: theme.background
            border.width: 1
            border.color: theme.lighterBackground

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 18
                spacing: 10

                Text {
                    text: qsTr("Cut %1 marked lines?").arg(backend.markCount)
                    color: theme.foreground
                    font.family: win.monoFamily
                    font.pixelSize: 15
                }
                Text {
                    Layout.fillWidth: true
                    text: qsTr("The lines are removed from the file. The original is kept next to it as .bak, so nothing is lost.")
                    color: theme.muted
                    wrapMode: Text.WordWrap
                    font.family: win.monoFamily
                    font.pixelSize: 12
                }
                Item { Layout.fillHeight: true }
                RowLayout {
                    Layout.alignment: Qt.AlignRight
                    spacing: 7
                    FlatButton {
                        label: qsTr("Keep the file as it is")
                        onClicked: win.confirmCutOpen = false
                    }
                    FlatButton {
                        label: qsTr("Cut the lines")
                        primary: true
                        onClicked: {
                            win.confirmCutOpen = false
                            backend.cutMarked()
                        }
                    }
                }
            }
        }
    }

    // Go to line
    Rectangle {
        visible: win.goToOpen
        anchors.fill: parent
        color: Qt.rgba(0, 0, 0, 0.55)
        z: 12

        Rectangle {
            anchors.centerIn: parent
            width: 360
            height: 140
            radius: Math.min(8, theme.radius)
            color: theme.background
            border.width: 1
            border.color: theme.lighterBackground

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 18
                spacing: 10

                Text {
                    text: qsTr("Go to line")
                    color: theme.foreground
                    font.family: win.monoFamily
                    font.pixelSize: 14
                }

                TextField {
                    id: goToField
                    Layout.fillWidth: true
                    placeholderText: qsTr("1,000")
                    font.family: win.monoFamily
                    font.pixelSize: 14
                    onAccepted: {
                        var value = parseInt(goToField.text.replace(/,/g, ""))
                        if (!isNaN(value) && value >= 1) {
                            win.revealLine(Math.min(value - 1, backend.lineCount - 1))
                            win.goToOpen = false
                            editorArea.forceActiveFocus()
                        }
                    }
                }

                Text {
                    text: qsTr("Line 1 to %1").arg(backend.lineCount.toLocaleString(Qt.locale("en_US")))
                    color: theme.muted
                    font.family: win.monoFamily
                    font.pixelSize: 11
                }
            }

            Component.onCompleted: goToField.forceActiveFocus()
        }
    }

    // Shortcut help
    Rectangle {
        visible: win.helpOpen
        anchors.fill: parent
        color: Qt.rgba(0, 0, 0, 0.6)
        z: 13

        Rectangle {
            anchors.centerIn: parent
            width: 520
            height: 420
            radius: Math.min(8, theme.radius)
            color: theme.background
            border.width: 1
            border.color: theme.lighterBackground

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 20
                spacing: 8

                Text {
                    text: qsTr("Shortcuts")
                    color: theme.foreground
                    font.family: win.monoFamily
                    font.pixelSize: 16
                }

                Repeater {
                    model: [
                        ["Ctrl+O", qsTr("Open a file")],
                        ["Ctrl+F", qsTr("Find in the file")],
                        ["Ctrl+B", qsTr("Mark or unmark the current line")],
                        ["Ctrl+Shift+B", qsTr("Mark every line that matched the search")],
                        ["Ctrl+Shift+A", qsTr("Sort lines A→Z")],
                        ["Ctrl+Shift+E", qsTr("Sort lines Z→A")],
                        ["Ctrl+Shift+D", qsTr("Remove duplicate lines")],
                        ["Ctrl+G", qsTr("Go to a line number")],
                        ["Shift+wheel", qsTr("Scroll long lines sideways")],
                        ["↑ ↓ PgUp PgDn", qsTr("Move through the file")],
                        ["Esc", qsTr("Close a panel")],
                        ["Ctrl+Q", qsTr("Quit")]
                    ]

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 16
                        Text {
                            Layout.preferredWidth: 120
                            text: modelData[0]
                            color: theme.accent
                            font.family: win.monoFamily
                            font.pixelSize: 12
                        }
                        Text {
                            Layout.fillWidth: true
                            text: modelData[1]
                            color: theme.foreground
                            font.family: win.monoFamily
                            font.pixelSize: 12
                            elide: Text.ElideRight
                        }
                    }
                }

                Item { Layout.fillHeight: true }

                FlatButton {
                    Layout.alignment: Qt.AlignRight
                    label: qsTr("Close")
                    onClicked: win.helpOpen = false
                }
            }
        }
    }
}
