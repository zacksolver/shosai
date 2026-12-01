import QtQuick
import QtQuick.Controls
import QtQuick.Controls.Material
import QtQuick.Layouts
import QtCore
import Shosai

ApplicationWindow {
    id: win
    width: 1180
    height: 780
    minimumWidth: 780
    minimumHeight: 520
    visible: true
    color: "transparent"
    title: (win.dirty ? "● " : "") + (backend.fileName.length > 0 ? backend.fileName + " — Shosai" : "Shosai")

    Material.theme: theme.light ? Material.Light : Material.Dark
    Material.accent: theme.accent
    Material.primary: theme.accent
    Material.background: theme.background
    Material.foreground: theme.foreground
    Material.roundedScale: theme.radius

    readonly property var themeRef: theme
    // The current tab (src/tabs.h). Every `backend.` in this file means the tab on screen.
    readonly property QtObject backend: tabs.current
    // The tab whose document the editor shows; its view (cursor, scroll) is saved on switching.
    property QtObject shownTab: null
    // The current tab's editor and its parts (each tab has its own; see editorRepeater).
    readonly property Item editorView: {
        var b = win.backend
        for (var i = 0; i < editorRepeater.count; ++i) {
            var item = editorRepeater.itemAt(i)
            if (item && item.tab === b)
                return item
        }
        return null
    }
    // While a tab is being added or closed there can be a moment with no editor; bindings then read
    // these hidden stand-ins instead of null.
    readonly property Item editor: editorView ? editorView.editorItem : noEditor
    readonly property Item lineNumbers: editorView ? editorView.lineNumbersItem : noLineNumbers
    readonly property Item scroller: editorView ? editorView.scrollerItem : noScroller
    TextArea { id: noEditor; visible: false; enabled: false }
    LineNumbers { id: noLineNumbers; visible: false }
    ScrollView { id: noScroller; visible: false }
    property string monoFamily: "Azeret Mono"
    property string uiFamily: "Anybody"
    property int rowHeight: 22

    // Large-file view state
    property int currentLine: 0
    property real hOffset: 0

    property bool findOpen: false
    property bool replaceOpen: false
    property bool resultsOpen: false
    property bool helpOpen: false
    property bool confirmCutOpen: false
    property bool goToOpen: false
    property bool selectLinesOpen: false
    // The line a Ctrl+click marked (0-based); a Shift+click then selects from it to the clicked line. -1: none.
    property int lineAnchor: -1
    property bool unsavedOpen: false
    property bool saveAsOpen: false
    // The tab whose file the rename box is renaming (-1: closed).
    property int renameIndex: -1
    // The tab the right-click menu was opened on.
    property int tabMenuIndex: -1
    property bool caseSensitive: false
    property bool wholeWord: false
    property bool forceClose: false

    // What to do once the document is saved or discarded (open, new, quit).
    property var pendingAction: null
    property var afterSave: null

    // Editor state
    property string indentUnit: "    "
    property var matches: []
    property int matchIndex: -1
    property string findQuery: ""
    // Boxes drawn over the matches currently on screen ({x, y, w, h}). Only
    // the visible ones, so 100,000 matches cost the same as ten.
    property var visibleMatches: []
    // Bookmarked lines in the editor (src/bookmarks.h). Not an edit: no unsaved dot.
    property int bookmarkCount: 0

    readonly property bool dirty: backend.modified
    // Selection state from positions: reading editor.selectedText copies the
    // whole selection (megabytes after Ctrl+A) every time a binding runs.
    readonly property bool hasSelection: editor.selectionEnd > editor.selectionStart
    readonly property int selectionLength: editor.selectionEnd - editor.selectionStart
    function selectionSpansLines() {
        return win.hasSelection
            && lineNumbers.lineOfPosition(editor.selectionStart) !== lineNumbers.lineOfPosition(editor.selectionEnd)
    }
    readonly property bool isMarkdown: backend.editMode && backend.language === "markdown"
    // Markdown shows either its source or its preview, never both (a 1 saved by the old split view reads as preview).
    readonly property bool showPreview: win.isMarkdown && prefs.mdView !== 0
    readonly property bool showSource: !win.isMarkdown || prefs.mdView === 0

    // Secondary text: halfway between text and background, readable on any theme.
    readonly property color subtle: Qt.tint(theme.background, win.tint(theme.foreground, 0.55))
    // Readout's hairlines between cells, from the theme.
    readonly property color lineColor: theme.lighterBackground
    // Find matches on the scale: the theme's yellow (accent when the theme has none).
    readonly property color matchColor: theme.warning
    readonly property color panelColor: win.tint(theme.darkerBackground, Math.min(1, prefs.opacity + 0.05))
    // Menus and dialogs stay solid so they read clearly over the text.
    readonly property color popupColor: theme.background

    function tint(c, a) {
        var k = Qt.lighter(c, 1.0)
        return Qt.rgba(k.r, k.g, k.b, a)
    }

    Settings {
        id: prefs
        objectName: "prefs"
        category: "view"
        property real opacity: 0.86
        property int fontSize: 14
        property bool wrap: false
        property bool lineNumbers: true
        property bool highlightLine: true
        property bool vivid: true
        property bool autoSave: true
        property bool hoverMenus: true
        property int mdView: 2      // 0 source, 2 preview (1 was the removed split view)
    }

    background: Rectangle {
        color: win.tint(theme.background, prefs.opacity)
    }

    // The gutter of the large-file view is measured from the widest number the
    // file can produce, so it never jumps while scrolling.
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

    FontMetrics {
        id: editorMetrics
        font: editor.font
    }

    property int gutterWidth: Math.max(58, gutterMetrics.width + 30)

    // ───────────────────────────── components ─────────────────────────────

    component FlatButton: Rectangle {
        id: button
        property string label: ""
        property string tip: ""
        property bool primary: false
        property bool active: true
        property bool toggled: false
        signal clicked()

        implicitWidth: buttonText.implicitWidth + 24
        implicitHeight: 32
        radius: Math.min(4, theme.radius)
        color: !button.active ? "transparent"
             : button.primary ? (pointer.pressed ? Qt.darker(theme.accent, 1.15) : pointer.containsMouse ? Qt.lighter(theme.accent, 1.12) : theme.accent)
             : button.toggled ? win.tint(theme.accent, 0.2)
             : pointer.pressed ? win.tint(theme.lighterBackground, 0.9)
             : pointer.containsMouse ? win.tint(theme.lighterBackground, 0.6)
             : "transparent"
        border.width: 1
        border.color: button.primary ? theme.accent : button.toggled ? theme.accent : win.lineColor
        opacity: button.active ? 1 : 0.35

        Behavior on color { ColorAnimation { duration: 90 } }

        Text {
            id: buttonText
            anchors.centerIn: parent
            text: button.label
            color: button.primary ? theme.accentForeground : theme.foreground
            font.pixelSize: 14
            font.weight: button.primary || button.toggled ? Font.Bold : Font.Normal
        }

        MouseArea {
            id: pointer
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: if (button.active) button.clicked()
        }

        ToolTip.visible: button.tip.length > 0 && pointer.containsMouse
        ToolTip.delay: 600
        ToolTip.text: button.tip
    }

    // A header menu title: flat text that opens its menu below it.
    component MenuButton: Rectangle {
        id: menuButton
        property string label: ""
        property Menu menu: null
        implicitWidth: menuText.implicitWidth + 24
        implicitHeight: 32
        radius: Math.min(4, theme.radius)
        color: (menu && menu.visible) ? win.tint(theme.lighterBackground, 0.9)
             : menuPointer.containsMouse ? win.tint(theme.lighterBackground, 0.6) : "transparent"

        Text {
            id: menuText
            anchors.centerIn: parent
            text: menuButton.label
            color: theme.foreground
            font.pixelSize: 15
        }
        MouseArea {
            id: menuPointer
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: win.openHeaderMenu(menuButton, false)
            // Only a pointer that really moves on the title counts: Qt also sends hover events at the
            // same spot when a window appears, or its content changes, under a pointer at rest.
            property point last: Qt.point(-1, -1)
            onEntered: last = Qt.point(mouseX, mouseY)
            onPositionChanged: (mouse) => {
                if (mouse.x === last.x && mouse.y === last.y)
                    return
                last = Qt.point(mouse.x, mouse.y)
                if (prefs.hoverMenus)
                    win.hoverHeaderMenu(menuButton)
            }
            onExited: if (prefs.hoverMenus) { menuOpenTimer.stop(); menuCloseTimer.restart() }
        }
        readonly property bool pointerOver: menuPointer.containsMouse
    }

    // The header menus (File … Window): a click opens one; with "Open menus on hover" resting the
    // pointer on a title opens it, moving to another title switches, and leaving both the title and
    // its menu closes it a moment later (time to cross the gap between them).
    property Item headerMenuButton: null
    property Item hoverCandidate: null
    function openHeaderMenu(button, byHover) {
        if (!button || !button.menu)
            return
        menuCloseTimer.stop()
        menuOpenTimer.stop()
        if (win.headerMenuButton && win.headerMenuButton !== button && win.headerMenuButton.menu.visible)
            win.headerMenuButton.menu.close()
        win.headerMenuButton = button
        // A clicked menu takes the keyboard (arrows, Enter, Esc); a hovered one leaves it with the
        // editor, so the pointer brushing the header never swallows what you type.
        button.menu.focus = !byHover
        if (!button.menu.visible) {
            // Not modal: the other titles keep seeing the pointer while a menu is open.
            button.menu.modal = false
            button.menu.popup(button, 0, button.height + 4)
        } else if (!byHover) {
            button.menu.forceActiveFocus()
        }
    }
    // The pointer moves on a title: with a menu already open, switch at once; else open after a short
    // rest, so sweeping across the header to somewhere else opens nothing.
    function hoverHeaderMenu(button) {
        if (button.menu && button.menu.visible)
            return
        if (win.headerMenuButton && win.headerMenuButton.menu.visible) {
            win.openHeaderMenu(button, true)
            return
        }
        if (win.hoverCandidate !== button || !menuOpenTimer.running) {
            win.hoverCandidate = button
            menuOpenTimer.restart()
        }
    }
    Timer {
        id: menuOpenTimer
        interval: 120
        onTriggered: if (win.hoverCandidate && win.hoverCandidate.pointerOver) win.openHeaderMenu(win.hoverCandidate, true)
    }
    Timer {
        id: menuCloseTimer
        interval: 350
        onTriggered: {
            var button = win.headerMenuButton
            if (!prefs.hoverMenus || !button || !button.menu.visible)
                return
            if (button.pointerOver || button.menu.pointerOver)
                return
            button.menu.close()
        }
    }

    component NMenu: Menu {
        id: nmenu
        implicitWidth: 300
        topPadding: 6
        bottomPadding: 6
        // The pointer is on the menu (its items included): a hover-opened menu stays open.
        property int hoveredItems: 0
        readonly property bool pointerOver: menuHover.hovered || hoveredItems > 0
        onClosed: hoveredItems = 0
        onPointerOverChanged: if (!pointerOver && prefs.hoverMenus && win.headerMenuButton && win.headerMenuButton.menu === nmenu) menuCloseTimer.restart()
        background: Rectangle {
            HoverHandler { id: menuHover }
            implicitWidth: 300
            color: win.popupColor
            radius: Math.min(8, theme.radius)
            border.width: 1
            border.color: theme.lighterBackground
        }
        delegate: NMenuItem {}
    }

    component NMenuItem: MenuItem {
        id: item
        property string hint: ""
        // Tells its menu the pointer is on it (a hover-opened menu stays open; see NMenu.pointerOver).
        onHoveredChanged: if (item.menu && item.menu.hoveredItems !== undefined)
            item.menu.hoveredItems = Math.max(0, item.menu.hoveredItems + (hovered ? 1 : -1))
        implicitHeight: 32
        leftPadding: 10
        rightPadding: 12
        indicator: Item {}
        contentItem: RowLayout {
            spacing: 10
            Text {
                Layout.preferredWidth: 14
                text: item.checkable && item.checked ? "✓" : ""
                color: theme.accent
                font.pixelSize: 13
            }
            Text {
                Layout.fillWidth: true
                text: item.text
                color: theme.foreground
                opacity: item.enabled ? 1 : 0.4
                elide: Text.ElideRight
                font.family: win.monoFamily
                font.pixelSize: 13
                font.features: { "liga": 0, "calt": 0 }   // "file" stays four letters
            }
            Text {
                text: item.subMenu ? "›" : item.hint
                color: win.subtle
                opacity: item.enabled ? 1 : 0.4
                font.family: win.monoFamily
                font.pixelSize: 13
            }
        }
        arrow: Item {}
        background: Rectangle {
            x: 4
            width: item.width - 8
            radius: Math.min(5, theme.radius)
            color: item.highlighted ? win.tint(theme.accent, 0.2) : "transparent"
        }
    }

    // A status-bar readout cell: a quiet name and its value in the text face, a hairline on the left.
    component StatusItem: Rectangle {
        id: statusItem
        property string name: ""
        property string label: ""
        property string name2: ""
        property string label2: ""
        property bool clickable: false
        signal clicked()
        implicitWidth: statusRow.implicitWidth + 24
        Layout.fillHeight: true
        color: statusItem.clickable && statusMouse.containsMouse ? win.tint(theme.lighterBackground, 0.6) : "transparent"
        Rectangle { width: 1; height: parent.height; color: win.lineColor }
        Row {
            id: statusRow
            anchors.centerIn: parent
            spacing: 5
            Text { visible: statusItem.name.length > 0; text: statusItem.name; color: win.subtle; font.pixelSize: 14; anchors.baseline: statusValue.baseline }
            Text { id: statusValue; text: statusItem.label; color: theme.foreground; font.family: win.monoFamily; font.pixelSize: 13 }
            Item { visible: statusItem.name2.length > 0; width: 4; height: 1 }
            Text { visible: statusItem.name2.length > 0; text: statusItem.name2; color: win.subtle; font.pixelSize: 14; anchors.baseline: statusValue.baseline }
            Text { visible: statusItem.name2.length > 0; text: statusItem.label2; color: theme.foreground; font.family: win.monoFamily; font.pixelSize: 13 }
        }
        MouseArea {
            id: statusMouse
            anchors.fill: parent
            hoverEnabled: statusItem.clickable
            enabled: statusItem.clickable
            cursorShape: Qt.PointingHandCursor
            onClicked: statusItem.clicked()
        }
    }

    component NSeparator: MenuSeparator {
        topPadding: 3
        bottomPadding: 3
        contentItem: Rectangle {
            implicitHeight: 1
            color: theme.lighterBackground
        }
    }

    component ModalBox: Rectangle {
        id: dialogRoot
        default property alias content: box.data
        property int boxWidth: 420
        property int boxHeight: 160
        signal dismissed()
        anchors.fill: parent
        color: Qt.rgba(0, 0, 0, 0.5)
        visible: false
        MouseArea { anchors.fill: parent; onClicked: dialogRoot.dismissed() }
        Rectangle {
            id: box
            anchors.centerIn: parent
            width: dialogRoot.boxWidth
            height: dialogRoot.boxHeight
            radius: Math.min(10, theme.radius)
            color: win.popupColor
            border.width: 1
            border.color: theme.lighterBackground
            MouseArea { anchors.fill: parent }
        }
    }

    // ───────────────────────────── document flow ─────────────────────────────

    function focusEditor() {
        if (backend.editMode)
            editor.forceActiveFocus()
        else
            bigArea.forceActiveFocus()
    }

    // Runs action now, or after asking what to do with unsaved changes.
    function guard(action) {
        if (win.dirty) {
            win.pendingAction = action
            win.unsavedOpen = true
        } else {
            action()
        }
    }

    function save(then) {
        if (!backend.editMode)
            return
        win.afterSave = then || null
        if (backend.untitled) {
            backend.saveAs()
            return
        }
        if (backend.saveText(editor.text)) {
            backend.markSaved()
            var next = win.afterSave
            win.afterSave = null
            if (next)
                next()
        }
    }

    // Rename a tab's file on disk. A tab with no file yet gets Save as instead (there is nothing to rename).
    function renameTab(index) {
        var tab = tabs.items[index]
        if (!tab)
            return
        if (tab.filePath.length === 0) {
            tabs.currentIndex = index
            win.saveAs()
            return
        }
        win.renameIndex = index
    }

    function saveAs() {
        if (!backend.editMode)
            return
        win.afterSave = null
        backend.saveAs()
    }

    function finishSaveTo(path) {
        if (backend.saveTextTo(path, editor.text)) {
            backend.markSaved()
            var next = win.afterSave
            win.afterSave = null
            if (next)
                next()
        }
    }

    // Files open in tabs: a new tab, unless the file is open already or this tab is blank.
    // A new file: "New text file.txt" in the folder of the file on screen (src/tabs.h newFile).
    function newDocument() { tabs.newFile() }
    function openPicker() { backend.openWithPicker() }
    function openPath(path) { tabs.openPaths([path]) }

    // ───────── tabs ─────────

    // A tab came to the front: its editor already holds its text, cursor and scroll; bring the
    // window's own state (indent, matches, bookmark count) in line with it.
    function showCurrentTab() {
        if (win.shownTab === backend || !win.editorView)
            return
        if (win.shownTab)
            win.shownTab.viewState = { line: win.currentLine }
        win.currentLine = backend.viewState.line || 0
        win.indentUnit = win.editorView.indent
        win.matches = []
        win.matchIndex = -1
        win.bookmarkCount = backend.bookmarkCount(win.editorView.editorItem.textDocument)
        win.shownTab = backend
        if (win.findOpen)
            Qt.callLater(win.recomputeMatches)
        previewPane.refresh()
        Qt.callLater(win.focusEditor)
    }

    // Closes a tab, asking first when it has unsaved changes.
    function closeTab(index) {
        var tab = tabs.items[index]
        if (!tab)
            return
        if (!tab.modified || (prefs.autoSave && tab.saveNow())) {
            tabs.closeTab(index)
            return
        }
        tabs.currentIndex = index
        win.guard(function () { tabs.closeTab(tabs.currentIndex) })
    }

    function cycleTab(step) {
        if (tabs.count > 1)
            tabs.currentIndex = (tabs.currentIndex + step + tabs.count) % tabs.count
    }

    Connections {
        target: tabs
        function onCurrentChanged() { win.lineAnchor = -1; win.showCurrentTab() }
    }
    onIndentUnitChanged: if (win.editorView) win.editorView.indent = win.indentUnit
    onEditorViewChanged: win.showCurrentTab()

    // After a file was read into the current tab (see the editor's onEditorTextReady).
    function afterLoad() {
        win.indentUnit = win.editorView.indent
        win.matches = []
        win.matchIndex = -1
        win.bookmarkCount = 0
        if (win.findOpen)
            win.recomputeMatches()
        previewPane.refresh()
        Qt.callLater(win.focusEditor)
    }

    function detectIndent(text, language) {
        if (language === "makefile")
            return "\t"
        var sample = text.substring(0, 200000)
        var tabs = (sample.match(/\n\t/g) || []).length
        var spaces2 = (sample.match(/\n  (?! )/g) || []).length
        var spaces4 = (sample.match(/\n    /g) || []).length
        if (tabs > spaces2 + spaces4)
            return "\t"
        if (spaces2 > spaces4 * 1.5 && spaces2 > 3)
            return "  "
        return "    "
    }

    // ───────────────────────────── editing helpers ─────────────────────────────

    // [start, end) of the whole lines the selection (or cursor) touches.
    function selectedLineRange(fullText) {
        var text = fullText !== undefined ? fullText : editor.text
        var a = editor.selectionStart
        var b = editor.selectionEnd
        // A selection ending at the start of a line does not include that line.
        if (b > a && text.charAt(b - 1) === "\n")
            b -= 1
        var start = text.lastIndexOf("\n", a - 1) + 1
        var end = text.indexOf("\n", b)
        if (end < 0)
            end = text.length
        return { start: start, end: end }
    }

    function replaceRange(start, end, replacement, selectAfter) {
        backend.replaceText(editor.textDocument, start, end, replacement)
        if (selectAfter)
            editor.select(start, start + replacement.length)
        else
            editor.cursorPosition = Math.min(start + replacement.length, editor.length)
    }

    // 0 A→Z, 1 Z→A, 2 shortest first, 3 longest first, 4 remove duplicates, 5 reverse
    function lineOperation(op) {
        if (!backend.editMode) {
            if (op <= 3)
                backend.sortLines(op)
            else if (op === 4)
                backend.removeDuplicates()
            return
        }
        var multi = win.selectionSpansLines()
        var all = editor.text
        var range = multi ? win.selectedLineRange(all) : { start: 0, end: all.length }
        var before = all.substring(range.start, range.end)
        var after = backend.transformLines(before, op)
        var names = [qsTr("Sorted A→Z"), qsTr("Sorted Z→A"), qsTr("Sorted shortest line first"),
                     qsTr("Sorted longest line first"), qsTr("Removed duplicate lines"), qsTr("Reversed line order")]
        if (after === before) {
            backend.setStatusText(names[op] + qsTr(" — nothing changed."))
            return
        }
        win.replaceRange(range.start, range.end, after, multi)
        var count = after.length === 0 ? 0 : after.split("\n").length
        var removed = before.split("\n").length - count
        backend.setStatusText(names[op] + (op === 4 ? qsTr(": %1 removed.").arg(removed)
                                                    : qsTr(": %1 lines.").arg(count))
                              + (multi ? qsTr(" (selection)") : ""))
        editor.forceActiveFocus()
    }

    function indentLines(outdent) {
        var all = editor.text
        var range = win.selectedLineRange(all)
        var lines = all.substring(range.start, range.end).split("\n")
        var unit = win.indentUnit
        for (var i = 0; i < lines.length; ++i) {
            if (!outdent) {
                if (lines[i].length > 0)
                    lines[i] = unit + lines[i]
            } else if (lines[i].startsWith("\t")) {
                lines[i] = lines[i].substring(1)
            } else {
                var n = 0
                while (n < unit.length && n < lines[i].length && lines[i].charAt(n) === " ")
                    ++n
                lines[i] = lines[i].substring(n)
            }
        }
        win.replaceRange(range.start, range.end, lines.join("\n"), true)
    }

    function toggleComment() {
        var prefix = backend.lineComment
        if (prefix.length === 0) {
            backend.setStatusText(qsTr("%1 has no line comments.").arg(backend.languageName))
            return
        }
        var bare = prefix.trim()
        var all = editor.text
        var range = win.selectedLineRange(all)
        var lines = all.substring(range.start, range.end).split("\n")
        var allCommented = true
        var indent = 100000
        for (var i = 0; i < lines.length; ++i) {
            var trimmed = lines[i].trim()
            if (trimmed.length === 0)
                continue
            if (!trimmed.startsWith(bare))
                allCommented = false
            indent = Math.min(indent, lines[i].length - lines[i].replace(/^\s+/, "").length)
        }
        if (indent === 100000)
            indent = 0
        for (var j = 0; j < lines.length; ++j) {
            if (lines[j].trim().length === 0)
                continue
            if (allCommented) {
                var at = lines[j].indexOf(bare)
                var cut = lines[j].substr(at, prefix.length) === prefix ? prefix.length : bare.length
                lines[j] = lines[j].substring(0, at) + lines[j].substring(at + cut)
            } else {
                lines[j] = lines[j].substring(0, indent) + prefix + lines[j].substring(indent)
            }
        }
        var multi = editor.selectionEnd > editor.selectionStart
        var cursor = editor.cursorPosition
        var replaced = lines.join("\n")
        var delta = replaced.length - (range.end - range.start)
        backend.replaceText(editor.textDocument, range.start, range.end, replaced)
        if (multi)
            editor.select(range.start, range.start + replaced.length)
        else
            editor.cursorPosition = Math.max(range.start, Math.min(editor.length, cursor + delta))
    }

    function duplicateLines() {
        var all = editor.text
        var range = win.selectedLineRange(all)
        var block = all.substring(range.start, range.end)
        backend.replaceText(editor.textDocument, range.end, range.end, "\n" + block)
        editor.select(range.end + 1, range.end + 1 + block.length)
    }

    function moveLines(up) {
        var range = win.selectedLineRange()
        var text = editor.text
        if (up && range.start === 0)
            return
        if (!up && range.end >= text.length)
            return
        var block = text.substring(range.start, range.end)
        if (up) {
            var prevStart = text.lastIndexOf("\n", range.start - 2) + 1
            var prev = text.substring(prevStart, range.start - 1)
            win.replaceRange(prevStart, range.end, block + "\n" + prev, false)
            editor.select(prevStart, prevStart + block.length)
        } else {
            var nextEnd = text.indexOf("\n", range.end + 1)
            if (nextEnd < 0)
                nextEnd = text.length
            var next = text.substring(range.end + 1, nextEnd)
            win.replaceRange(range.start, nextEnd, next + "\n" + block, false)
            var at = range.start + next.length + 1
            editor.select(at, at + block.length)
        }
    }

    function newlineWithIndent() {
        var text = editor.text
        var pos = editor.selectionStart
        if (editor.selectionEnd > pos)
            editor.remove(pos, editor.selectionEnd)
        text = editor.text
        var lineStart = text.lastIndexOf("\n", pos - 1) + 1
        var line = text.substring(lineStart, pos)
        var indent = line.match(/^[ \t]*/)[0]
        var trimmed = line.replace(/\s+$/, "")
        var last = trimmed.charAt(trimmed.length - 1)
        if (last === "{" || last === "[" || last === "(" || (last === ":" && (backend.language === "python" || backend.language === "yaml")))
            indent += win.indentUnit
        editor.insert(pos, "\n" + indent)
        editor.cursorPosition = pos + 1 + indent.length
    }

    function goToLine(line) {
        if (backend.editMode) {
            var target = Math.max(0, Math.min(line, lineNumbers.lineCount - 1))
            editor.cursorPosition = lineNumbers.positionOfLine(target)
            editor.forceActiveFocus()
            win.centerCursor()
        } else {
            win.revealLine(Math.min(line, backend.lineCount - 1))
            bigArea.forceActiveFocus()
        }
    }

    // Selects whole lines from..to (1-based, either order). Returns an error text, or "" when done.
    function selectLines(from, to) { return win.selectLineSpan(from, to, false) }

    // byClick: the mouse picked "to", so the cursor ends on that line and the view stays where it is.
    function selectLineSpan(from, to, byClick) {
        var span = backend.lineRangeSpan(editor.textDocument, from, to)
        if (span.length !== 2)
            return qsTr("Use line numbers from 1 to %1.").arg(lineNumbers.lineCount.toLocaleString(Qt.locale("en_US"), "f", 0))
        if (byClick && to >= from) {
            editor.cursorPosition = span[0]
            editor.moveCursorSelection(span[1], TextEdit.SelectCharacters)
        } else {
            // The cursor ends on the first line, so the top of the selection is what scrolls into view.
            editor.cursorPosition = span[1]
            editor.moveCursorSelection(span[0], TextEdit.SelectCharacters)
        }
        editor.forceActiveFocus()
        if (!byClick)
            win.centerCursor()
        var count = Math.abs(to - from) + 1
        backend.setStatusText(count === 1 ? qsTr("Selected line %1.").arg(Math.min(from, to))
                                          : qsTr("Selected %1 lines (%2 to %3).").arg(count).arg(Math.min(from, to)).arg(Math.max(from, to)))
        return ""
    }

    // Ctrl+click: remember the line a following Shift+click selects from.
    function markLineAnchor(line) {
        if (line < 0)
            return
        win.lineAnchor = line
        backend.setStatusText(qsTr("Line %1 marked. Shift+click another line to select every line in between.").arg(line + 1))
    }

    // Shift+click after a Ctrl+click: select whole lines from the marked line to this one.
    function selectToLineAnchor(line) {
        if (win.lineAnchor < 0 || line < 0)
            return
        if (win.lineAnchor >= lineNumbers.lineCount) {
            win.lineAnchor = -1
            return
        }
        win.selectLineSpan(win.lineAnchor + 1, line + 1, true)
    }

    // Scrolls so the line sits in the middle of the editor, without moving the cursor.
    function scrollToLine(line) {
        var f = scroller.contentItem
        var pos = lineNumbers.positionOfLine(Math.max(0, Math.round(line)))
        var y = editor.positionToRectangle(pos).y - f.height / 2
        f.contentY = Math.max(0, Math.min(y, f.contentHeight - f.height))
    }

    function centerCursor() {
        var f = scroller.contentItem
        var y = editor.cursorRectangle.y - f.height / 2
        f.contentY = Math.max(0, Math.min(y, f.contentHeight - f.height))
    }

    // ───────────────────────────── find ─────────────────────────────

    function openFind(withReplace) {
        win.findOpen = true
        win.replaceOpen = !!withReplace && backend.editMode
        if (backend.editMode && win.hasSelection && win.selectionLength <= 200 && !win.selectionSpansLines())
            findField.text = editor.selectedText
        findField.forceActiveFocus()
        findField.selectAll()
        // The bar shows first; the search runs right after it is on screen.
        if (backend.editMode && findField.text.length > 0)
            findOpenTimer.restart()
    }

    function closeFind() {
        // A search still waiting for its timer has nothing left to show.
        findTimer.stop()
        findOpenTimer.stop()
        win.findOpen = false
        win.replaceOpen = false
        win.findQuery = ""
        win.visibleMatches = []
        win.focusEditor()
    }

    function isWordChar(c) { return /[A-Za-z0-9_]/.test(c) || (c > "\u007f" && c.toLowerCase() !== c.toUpperCase()) }

    function recomputeMatches() {
        var needle = findField.text
        if (!win.findOpen || !backend.editMode || needle.length === 0) {
            win.matches = []
            win.matchIndex = -1
            win.findQuery = needle
            win.updateVisibleMatches()
            return
        }
        // In C++: a few milliseconds on 8 MB, where a script search took a quarter of a second.
        var found = backend.findInDocument(editor.textDocument, needle, win.caseSensitive, win.wholeWord, 100000)
        win.matches = found
        win.findQuery = needle
        win.matchIndex = -1
        win.updateVisibleMatches()
        for (var i = 0; i < found.length; ++i) {
            if (found[i] >= editor.selectionStart) {
                win.matchIndex = i
                break
            }
        }
    }

    function updateVisibleMatches() {
        var n = win.findQuery.length
        if (!win.findOpen || !backend.editMode || n === 0 || win.matches.length === 0) {
            win.visibleMatches = []
            return
        }
        var f = scroller.contentItem
        var first = editor.positionAt(0, f.contentY)
        var last = editor.positionAt(editor.width, f.contentY + f.height)
        var lo = 0, hi = win.matches.length
        while (lo < hi) {
            var mid = (lo + hi) >> 1
            if (win.matches[mid] + n < first) lo = mid + 1
            else hi = mid
        }
        var boxes = []
        for (var i = lo; i < win.matches.length && win.matches[i] <= last && boxes.length < 400; ++i) {
            var a = editor.positionToRectangle(win.matches[i])
            var b = editor.positionToRectangle(win.matches[i] + n)
            var w = b.y === a.y ? b.x - a.x : n * editorMetrics.averageCharacterWidth
            boxes.push({ x: a.x, y: a.y, w: Math.max(2, w), h: a.height })
        }
        win.visibleMatches = boxes
    }

    // ───────── bookmarks ─────────

    function refreshBookmarks() {
        win.bookmarkCount = backend.bookmarkCount(editor.textDocument)
        lineNumbers.refresh()
    }

    // One line changes: adjust the count instead of recounting a long file.
    function toggleBookmark(line) {
        if (line < 0)
            return
        win.bookmarkCount += backend.toggleBookmark(editor.textDocument, line) ? 1 : -1
        lineNumbers.refresh()
    }

    function copySelection(cut) {
        if (!win.hasSelection)
            return
        var start = editor.selectionStart
        var end = editor.selectionEnd
        backend.copyRange(editor.textDocument, start, end)
        if (cut) {
            backend.replaceText(editor.textDocument, start, end, "")
            editor.cursorPosition = start
        }
    }

    function pastePlain() {
        var text = backend.clipboardText()
        if (text.length === 0)
            return
        var start = editor.selectionStart
        backend.replaceText(editor.textDocument, start, editor.selectionEnd, text)
        editor.cursorPosition = start + text.length
    }

    // Bookmarks every line holding the find-bar text; opens the find bar when it is empty.
    function bookmarkAllMatches() {
        if (findField.text.length === 0) {
            win.openFind(false)
            backend.setStatusText(qsTr("Type what the lines contain, then press Bookmark all (Ctrl+Shift+B)."))
            return
        }
        backend.bookmarkMatches(editor.textDocument, findField.text, win.caseSensitive, win.wholeWord)
        win.refreshBookmarks()
    }

    function goToBookmark(forward) {
        var line = backend.nextBookmark(editor.textDocument, lineNumbers.currentLine, forward)
        if (line < 0) {
            backend.setStatusText(qsTr("No bookmarks. Ctrl+B bookmarks the current line."))
            return
        }
        editor.cursorPosition = lineNumbers.positionOfLine(line)
        editor.forceActiveFocus()
        win.centerCursor()
    }

    // removeMarked: drop the bookmarked lines; otherwise keep only them. One Ctrl+Z undoes it.
    function removeBookmarked(removeMarked) {
        win.editBookmarked(function () { backend.removeBookmarkedLines(editor.textDocument, removeMarked) })
    }

    // Copies the bookmarked lines to the clipboard and removes them. One Ctrl+Z undoes it.
    function cutBookmarked() {
        win.editBookmarked(function () { backend.cutBookmarkedLines(editor.textDocument) })
    }

    function editBookmarked(action) {
        if (win.bookmarkCount === 0) {
            backend.setStatusText(qsTr("Nothing is bookmarked. Ctrl+B bookmarks the current line."))
            return
        }
        var cursorLine = lineNumbers.currentLine
        action()
        editor.cursorPosition = lineNumbers.positionOfLine(Math.min(cursorLine, lineNumbers.lineCount - 1))
        win.refreshBookmarks()
        if (win.findOpen)
            win.recomputeMatches()
        editor.forceActiveFocus()
    }

    function clearBookmarks() {
        backend.clearBookmarks(editor.textDocument)
        win.refreshBookmarks()
    }

    function selectMatch(i) {
        if (win.matches.length === 0)
            return
        win.matchIndex = (i + win.matches.length) % win.matches.length
        var at = win.matches[win.matchIndex]
        editor.select(at, at + findField.text.length)
        win.centerCursor()
    }

    function findNext() {
        if (!backend.editMode) {
            win.runFind()
            return
        }
        if (win.findQuery !== findField.text)
            win.recomputeMatches()
        if (win.matches.length === 0) {
            backend.setStatusText(qsTr("No matches for “%1”.").arg(findField.text))
            return
        }
        var pos = editor.selectionEnd
        for (var i = 0; i < win.matches.length; ++i)
            if (win.matches[i] >= pos || (win.matches[i] === editor.selectionStart && editor.selectionEnd === editor.selectionStart))
                return win.selectMatch(i)
        win.selectMatch(0)
    }

    function findPrevious() {
        if (win.findQuery !== findField.text)
            win.recomputeMatches()
        if (win.matches.length === 0)
            return
        var pos = editor.selectionStart
        for (var i = win.matches.length - 1; i >= 0; --i)
            if (win.matches[i] < pos)
                return win.selectMatch(i)
        win.selectMatch(win.matches.length - 1)
    }

    function selectionIsMatch() {
        var n = findField.text
        if (n.length === 0 || win.selectionLength !== n.length)
            return false
        var s = editor.selectedText
        return win.caseSensitive ? s === n : s.toLowerCase() === n.toLowerCase()
    }

    function replaceOne() {
        if (!win.selectionIsMatch()) {
            win.findNext()
            return
        }
        var at = editor.selectionStart
        backend.replaceText(editor.textDocument, at, editor.selectionEnd, replaceField.text)
        editor.cursorPosition = at + replaceField.text.length
        win.recomputeMatches()
        win.findNext()
    }

    function replaceAll() {
        win.recomputeMatches()
        if (win.matches.length === 0)
            return
        var text = editor.text
        var n = findField.text.length
        var out = ""
        var last = 0
        for (var i = 0; i < win.matches.length; ++i) {
            out += text.substring(last, win.matches[i]) + replaceField.text
            last = win.matches[i] + n
        }
        out += text.substring(last)
        var count = win.matches.length
        var cursor = editor.cursorPosition
        backend.replaceText(editor.textDocument, 0, editor.length, out)
        editor.cursorPosition = Math.min(cursor, editor.length)
        win.recomputeMatches()
        backend.setStatusText(qsTr("Replaced %1 matches.").arg(count))
    }

    // Large-file search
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

    function zoom(delta) {
        prefs.fontSize = delta === 0 ? 14 : Math.max(8, Math.min(40, prefs.fontSize + delta))
    }

    // ───────────────────────────── shortcuts ─────────────────────────────

    Shortcut { sequences: ["Ctrl+N", "Ctrl+T"]; onActivated: win.newDocument() }
    Shortcut { sequence: "Ctrl+W"; onActivated: win.closeTab(tabs.currentIndex) }
    Shortcut { sequence: "Ctrl+R"; onActivated: win.renameTab(tabs.currentIndex) }
    Shortcut { sequences: ["Ctrl+Tab", "Ctrl+PgDown"]; onActivated: win.cycleTab(1) }
    Shortcut { sequences: ["Ctrl+Shift+Tab", "Ctrl+Backtab", "Ctrl+PgUp"]; onActivated: win.cycleTab(-1) }
    Shortcut { sequence: "Ctrl+O"; onActivated: win.openPicker() }
    Shortcut { sequence: "Ctrl+S"; enabled: backend.editMode; onActivated: win.save() }
    Shortcut { sequence: "Ctrl+Shift+S"; enabled: backend.editMode; onActivated: win.saveAs() }
    Shortcut { sequence: "Ctrl+F"; onActivated: win.openFind(false) }
    Shortcut { sequence: "Ctrl+H"; enabled: backend.editMode; onActivated: win.openFind(true) }
    Shortcut { sequence: "F3"; onActivated: win.findNext() }
    Shortcut { sequence: "Shift+F3"; enabled: backend.editMode; onActivated: win.findPrevious() }
    Shortcut { sequence: "Ctrl+G"; onActivated: win.goToOpen = true }
    Shortcut { sequence: "Ctrl+Shift+G"; enabled: backend.editMode; onActivated: win.selectLinesOpen = true }
    Shortcut { sequence: "Ctrl+Shift+X"; enabled: backend.editMode; onActivated: win.cutBookmarked() }
    Shortcut { sequence: "Ctrl+/"; enabled: backend.editMode; onActivated: win.toggleComment() }
    Shortcut { sequence: "Ctrl+D"; enabled: backend.editMode; onActivated: win.duplicateLines() }
    Shortcut { sequence: "Alt+Up"; enabled: backend.editMode; onActivated: win.moveLines(true) }
    Shortcut { sequence: "Alt+Down"; enabled: backend.editMode; onActivated: win.moveLines(false) }
    Shortcut { sequence: "Ctrl+Shift+A"; onActivated: win.lineOperation(0) }
    Shortcut { sequence: "Ctrl+Shift+E"; onActivated: win.lineOperation(1) }
    Shortcut { sequence: "Ctrl+Shift+L"; onActivated: win.lineOperation(2) }
    Shortcut { sequence: "Ctrl+Shift+K"; onActivated: win.lineOperation(3) }
    Shortcut { sequence: "Ctrl+Shift+D"; onActivated: win.lineOperation(4) }
    Shortcut { sequence: "Ctrl+E"; enabled: win.isMarkdown; onActivated: prefs.mdView = prefs.mdView === 0 ? 2 : 0 }
    Shortcut { sequence: "Alt+Z"; onActivated: prefs.wrap = !prefs.wrap }
    Shortcut { sequences: ["Ctrl+=", "Ctrl++"]; onActivated: win.zoom(1) }
    Shortcut { sequence: "Ctrl+-"; onActivated: win.zoom(-1) }
    Shortcut { sequence: "Ctrl+0"; onActivated: win.zoom(0) }
    Shortcut {
        sequence: "Ctrl+B"
        onActivated: backend.editMode ? win.toggleBookmark(lineNumbers.currentLine) : backend.toggleMark(win.currentLine)
    }
    Shortcut {
        sequence: "Ctrl+Shift+B"
        onActivated: backend.editMode ? win.bookmarkAllMatches() : backend.markAllMatches()
    }
    Shortcut { sequence: "F2"; enabled: backend.editMode; onActivated: win.goToBookmark(true) }
    Shortcut { sequence: "Shift+F2"; enabled: backend.editMode; onActivated: win.goToBookmark(false) }
    Shortcut { sequence: "Ctrl+C"; enabled: !backend.editMode && backend.hasFile && !findField.activeFocus; onActivated: backend.copyLine(win.currentLine) }
    Shortcut { sequence: "Ctrl+Q"; onActivated: win.close() }
    Shortcut { sequence: "F1"; onActivated: win.helpOpen = true }
    Shortcut {
        sequence: "Escape"
        onActivated: {
            if (win.unsavedOpen || win.helpOpen || win.goToOpen || win.selectLinesOpen || win.confirmCutOpen || win.saveAsOpen || win.renameIndex >= 0) {
                win.renameIndex = -1
                win.unsavedOpen = false
                win.helpOpen = false
                win.goToOpen = false
                win.selectLinesOpen = false
                win.confirmCutOpen = false
                win.saveAsOpen = false
                win.focusEditor()
            } else if (win.findOpen) {
                win.closeFind()
            }
        }
    }

    // Ready to type the moment the window appears.
    Component.onCompleted: {
        win.showCurrentTab()
        Qt.callLater(win.focusEditor)
    }
    onActiveChanged: if (active && !activeFocusItem) win.focusEditor()

    // Quitting asks about each tab with unsaved changes in turn; a tab saved or discarded is closed.
    onClosing: (close) => {
        if (win.forceClose)
            return
        if (prefs.autoSave)
            tabs.saveAll()        // a tab that could not be saved still asks below
        var index = tabs.firstModified()
        if (index < 0)
            return
        close.accepted = false
        tabs.currentIndex = index
        win.guard(function () {
            tabs.closeTab(tabs.currentIndex)
            win.close()
        })
    }

    Connections {
        target: backend
        function onRequestGoToLine(line) { win.revealLine(line) }
        function onSaveAsChosen(path) { win.finishSaveTo(path) }
        function onSaveAsUnavailable(path) {
            saveAsField.text = path
            win.saveAsOpen = true
        }
    }

    // ───────────────────────────── menus ─────────────────────────────

    NMenu {
        id: fileMenu
        objectName: "fileMenu"
        NMenuItem { text: qsTr("New"); hint: "Ctrl+N"; onTriggered: win.newDocument() }
        NMenuItem { text: qsTr("Open…"); hint: "Ctrl+O"; onTriggered: win.openPicker() }
        NSeparator {}
        NMenuItem { text: qsTr("Save"); hint: "Ctrl+S"; enabled: backend.editMode; onTriggered: win.save() }
        NMenuItem { text: qsTr("Save as…"); hint: "Ctrl+Shift+S"; enabled: backend.editMode; onTriggered: win.saveAs() }
        NMenuItem { text: qsTr("Rename file…"); hint: "Ctrl+R"; onTriggered: win.renameTab(tabs.currentIndex) }
        NMenuItem { objectName: "autoSaveItem"; text: qsTr("Auto save"); checkable: true; checked: prefs.autoSave; onTriggered: prefs.autoSave = !prefs.autoSave }
        NSeparator {}
        NMenuItem { text: qsTr("Quit"); hint: "Ctrl+Q"; onTriggered: win.close() }
    }

    NMenu {
        id: editMenu
        objectName: "editMenu"
        NMenuItem { text: qsTr("Undo"); hint: "Ctrl+Z"; enabled: backend.editMode && editor.canUndo; onTriggered: { editor.undo(); editor.forceActiveFocus() } }
        NMenuItem { text: qsTr("Redo"); hint: "Ctrl+Shift+Z"; enabled: backend.editMode && editor.canRedo; onTriggered: { editor.redo(); editor.forceActiveFocus() } }
        NSeparator {}
        NMenuItem { text: qsTr("Cut"); hint: "Ctrl+X"; enabled: backend.editMode && win.hasSelection; onTriggered: { editor.cut(); editor.forceActiveFocus() } }
        NMenuItem {
            text: qsTr("Copy"); hint: "Ctrl+C"
            enabled: backend.editMode ? win.hasSelection : backend.hasFile
            onTriggered: {
                if (backend.editMode) { editor.copy(); editor.forceActiveFocus() }
                else backend.copyLine(win.currentLine)
            }
        }
        NMenuItem { text: qsTr("Paste"); hint: "Ctrl+V"; enabled: backend.editMode && editor.canPaste; onTriggered: { editor.paste(); editor.forceActiveFocus() } }
        NMenuItem { text: qsTr("Select all"); hint: "Ctrl+A"; enabled: backend.editMode; onTriggered: { editor.selectAll(); editor.forceActiveFocus() } }
        NSeparator {}
        NMenuItem { text: qsTr("Find"); hint: "Ctrl+F"; onTriggered: win.openFind(false) }
        NMenuItem { text: qsTr("Find and replace"); hint: "Ctrl+H"; enabled: backend.editMode; onTriggered: win.openFind(true) }
        NMenuItem { text: qsTr("Go to line"); hint: "Ctrl+G"; onTriggered: win.goToOpen = true }
        NMenuItem { text: qsTr("Select lines…"); hint: "Ctrl+Shift+G"; enabled: backend.editMode; onTriggered: win.selectLinesOpen = true }
        NSeparator {}
        NMenuItem { text: qsTr("Toggle comment"); hint: "Ctrl+/"; enabled: backend.editMode; onTriggered: win.toggleComment() }
        NMenuItem { text: qsTr("Duplicate line"); hint: "Ctrl+D"; enabled: backend.editMode; onTriggered: win.duplicateLines() }
        NMenuItem { text: qsTr("Move line up"); hint: "Alt+↑"; enabled: backend.editMode; onTriggered: win.moveLines(true) }
        NMenuItem { text: qsTr("Move line down"); hint: "Alt+↓"; enabled: backend.editMode; onTriggered: win.moveLines(false) }
    }

    NMenu {
        id: linesMenu
        objectName: "linesMenu"
        implicitWidth: 400
        NMenuItem { text: qsTr("Sort A → Z"); hint: "Ctrl+Shift+A"; enabled: !backend.busy; onTriggered: win.lineOperation(0) }
        NMenuItem { text: qsTr("Sort Z → A"); hint: "Ctrl+Shift+E"; enabled: !backend.busy; onTriggered: win.lineOperation(1) }
        NSeparator {}
        NMenuItem { text: qsTr("Shortest line first"); hint: "Ctrl+Shift+L"; enabled: !backend.busy; onTriggered: win.lineOperation(2) }
        NMenuItem { text: qsTr("Longest line first"); hint: "Ctrl+Shift+K"; enabled: !backend.busy; onTriggered: win.lineOperation(3) }
        NSeparator {}
        NMenuItem { text: qsTr("Remove duplicate lines"); hint: "Ctrl+Shift+D"; enabled: !backend.busy; onTriggered: win.lineOperation(4) }
        NMenuItem { text: qsTr("Reverse line order"); enabled: backend.editMode; onTriggered: win.lineOperation(5) }
        NSeparator {}
        NMenuItem { text: qsTr("Bookmark line"); hint: "Ctrl+B"; enabled: backend.editMode; onTriggered: win.toggleBookmark(lineNumbers.currentLine) }
        NMenuItem { text: qsTr("Bookmark lines matching the search"); hint: "Ctrl+Shift+B"; enabled: backend.editMode; onTriggered: win.bookmarkAllMatches() }
        NMenuItem { text: qsTr("Next / previous bookmark"); hint: "F2 / Shift+F2"; enabled: backend.editMode && win.bookmarkCount > 0; onTriggered: win.goToBookmark(true) }
        NMenuItem { text: qsTr("Remove bookmarked lines"); enabled: backend.editMode && win.bookmarkCount > 0; onTriggered: win.removeBookmarked(true) }
        NMenuItem { text: qsTr("Keep only bookmarked lines"); enabled: backend.editMode && win.bookmarkCount > 0; onTriggered: win.removeBookmarked(false) }
        NMenuItem { text: qsTr("Cut bookmarked lines"); hint: "Ctrl+Shift+X"; enabled: backend.editMode && win.bookmarkCount > 0; onTriggered: win.cutBookmarked() }
        NMenuItem { text: qsTr("Copy bookmarked lines"); enabled: backend.editMode && win.bookmarkCount > 0; onTriggered: backend.copyBookmarkedLines(editor.textDocument) }
        NMenuItem { text: qsTr("Clear bookmarks"); enabled: backend.editMode && win.bookmarkCount > 0; onTriggered: win.clearBookmarks() }
    }

    NMenu {
        id: viewMenu
        objectName: "viewMenu"
        implicitWidth: 320
        NMenuItem { text: qsTr("Markdown: source"); checkable: true; checked: win.isMarkdown && win.showSource; enabled: win.isMarkdown; hint: "Ctrl+E"; onTriggered: prefs.mdView = 0 }
        NMenuItem { text: qsTr("Markdown: preview"); checkable: true; checked: win.showPreview; enabled: win.isMarkdown; hint: "Ctrl+E"; onTriggered: prefs.mdView = 2 }
        NSeparator {}
        NMenuItem { text: qsTr("Word wrap"); hint: "Alt+Z"; checkable: true; checked: prefs.wrap; onTriggered: prefs.wrap = !prefs.wrap }
        NMenuItem { text: qsTr("Line numbers"); checkable: true; checked: prefs.lineNumbers; onTriggered: prefs.lineNumbers = !prefs.lineNumbers }
        NMenuItem { text: qsTr("Highlight current line"); checkable: true; checked: prefs.highlightLine; onTriggered: prefs.highlightLine = !prefs.highlightLine }
        NMenuItem { text: qsTr("Vivid syntax colours"); checkable: true; checked: prefs.vivid; onTriggered: prefs.vivid = !prefs.vivid }
        NSeparator {}
        NMenuItem { text: qsTr("Zoom in"); hint: "Ctrl+="; onTriggered: win.zoom(1) }
        NMenuItem { text: qsTr("Zoom out"); hint: "Ctrl+-"; onTriggered: win.zoom(-1) }
        NMenuItem { text: qsTr("Reset zoom"); hint: "Ctrl+0"; onTriggered: win.zoom(0) }
    }

    // Next to View: the see-through background and the list of shortcuts (they used to be header buttons).
    NMenu {
        id: windowMenu
        objectName: "windowMenu"
        implicitWidth: 300
        NMenuItem { text: qsTr("Background transparency…"); onTriggered: opacityPopup.open() }
        NMenuItem { text: qsTr("Keyboard shortcuts"); hint: "F1"; onTriggered: win.helpOpen = true }
        NSeparator {}
        NMenuItem { objectName: "hoverMenusItem"; text: qsTr("Open menus on hover"); checkable: true; checked: prefs.hoverMenus; onTriggered: prefs.hoverMenus = !prefs.hoverMenus }
    }

    // Right-click on a tab.
    NMenu {
        id: tabMenu
        objectName: "tabMenu"
        implicitWidth: 240
        NMenuItem { objectName: "tabMenuRename"; text: qsTr("Rename file…"); hint: "Ctrl+R"; onTriggered: win.renameTab(win.tabMenuIndex) }
        NMenuItem { text: qsTr("Close tab"); hint: "Ctrl+W"; onTriggered: win.closeTab(win.tabMenuIndex) }
    }

    NMenu {
        id: languageMenu
        implicitWidth: 220
        Instantiator {
            model: backend.languages
            delegate: NMenuItem {
                required property var modelData
                text: modelData.name
                checkable: true
                checked: backend.language === modelData.id
                onTriggered: backend.setLanguage(modelData.id)
            }
            onObjectAdded: (index, object) => languageMenu.insertItem(index, object)
            onObjectRemoved: (index, object) => languageMenu.removeItem(object)
        }
    }

    NMenu {
        id: contextMenu
        implicitWidth: 260
        NMenuItem { text: qsTr("Undo"); hint: "Ctrl+Z"; enabled: editor.canUndo; onTriggered: editor.undo() }
        NMenuItem { text: qsTr("Redo"); hint: "Ctrl+Shift+Z"; enabled: editor.canRedo; onTriggered: editor.redo() }
        NSeparator {}
        NMenuItem { text: qsTr("Cut"); hint: "Ctrl+X"; enabled: win.hasSelection; onTriggered: editor.cut() }
        NMenuItem { text: qsTr("Copy"); hint: "Ctrl+C"; enabled: win.hasSelection; onTriggered: editor.copy() }
        NMenuItem { text: qsTr("Paste"); hint: "Ctrl+V"; enabled: editor.canPaste; onTriggered: editor.paste() }
        NMenuItem { text: qsTr("Delete"); enabled: win.hasSelection; onTriggered: editor.remove(editor.selectionStart, editor.selectionEnd) }
        NMenuItem { text: qsTr("Select all"); hint: "Ctrl+A"; onTriggered: editor.selectAll() }
        NSeparator {}
        NMenu {
            title: qsTr("Lines")
            implicitWidth: 300
            NMenuItem { text: qsTr("Sort A → Z"); onTriggered: win.lineOperation(0) }
            NMenuItem { text: qsTr("Sort Z → A"); onTriggered: win.lineOperation(1) }
            NMenuItem { text: qsTr("Shortest first"); onTriggered: win.lineOperation(2) }
            NMenuItem { text: qsTr("Longest first"); onTriggered: win.lineOperation(3) }
            NMenuItem { text: qsTr("Remove duplicates"); onTriggered: win.lineOperation(4) }
            NMenuItem { text: qsTr("Reverse order"); onTriggered: win.lineOperation(5) }
        }
        NMenuItem { text: qsTr("Toggle comment"); hint: "Ctrl+/"; onTriggered: win.toggleComment() }
        onClosed: editor.forceActiveFocus()
    }

    Popup {
        id: opacityPopup
        objectName: "opacityPopup"
        x: 12
        y: 50
        width: 300
        padding: 16
        background: Rectangle {
            color: win.popupColor
            radius: Math.min(8, theme.radius)
            border.width: 1
            border.color: theme.lighterBackground
        }
        contentItem: ColumnLayout {
            spacing: 8
            RowLayout {
                Layout.fillWidth: true
                Text {
                    Layout.fillWidth: true
                    text: qsTr("Background opacity")
                    color: theme.foreground
                    font.pixelSize: 13
                }
                Text {
                    text: Math.round(prefs.opacity * 100) + "%"
                    color: theme.accent
                    font.family: win.monoFamily
                    font.pixelSize: 13
                }
            }
            Slider {
                Layout.fillWidth: true
                from: 0.3
                to: 1.0
                stepSize: 0.01
                value: prefs.opacity
                onMoved: prefs.opacity = value
            }
            RowLayout {
                spacing: 6
                Repeater {
                    model: [0.6, 0.75, 0.86, 1.0]
                    FlatButton {
                        required property real modelData
                        label: Math.round(modelData * 100) + "%"
                        toggled: Math.abs(prefs.opacity - modelData) < 0.005
                        onClicked: prefs.opacity = modelData
                    }
                }
            }
            Text {
                Layout.fillWidth: true
                text: qsTr("Text stays solid; only the background lets the desktop through. Hyprland blurs what is behind it when blur is on.")
                color: win.subtle
                wrapMode: Text.WordWrap
                font.pixelSize: 13
            }
        }
    }

    // ───────────────────────────── header ─────────────────────────────

    // Two rows: the menu bar (menus, view switch, tools), then one tab per open file.
    header: Column {
        width: parent ? parent.width : win.width

        Rectangle {
            id: menuBar
            width: parent.width
            height: 46
            color: win.panelColor

            Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: 1; color: win.lineColor }

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 8
                anchors.rightMargin: 8
                spacing: 2

                MenuButton { objectName: "menuTitleFile"; label: qsTr("File"); menu: fileMenu }
                MenuButton { objectName: "menuTitleEdit"; label: qsTr("Edit"); menu: editMenu }
                MenuButton { objectName: "menuTitleLines"; label: qsTr("Lines"); menu: linesMenu }
                MenuButton { objectName: "menuTitleView"; label: qsTr("View"); menu: viewMenu }
                MenuButton { objectName: "menuTitleWindow"; label: qsTr("Window"); menu: windowMenu }

                Item { Layout.fillWidth: true }

                // Markdown view switch
                Row {
                    visible: win.isMarkdown
                    spacing: 0
                    Repeater {
                        model: [qsTr("Source"), qsTr("Preview")]
                        FlatButton {
                            required property int index
                            required property string modelData
                            label: modelData
                            toggled: index === 0 ? win.showSource : win.showPreview
                            tip: qsTr("Ctrl+E switches views")
                            onClicked: prefs.mdView = index === 0 ? 0 : 2
                        }
                    }
                }

                Item { Layout.preferredWidth: 8; visible: win.isMarkdown }

                Text {
                    visible: !backend.editMode
                    text: backend.hasFile ? backend.fileDetails : ""
                    color: win.subtle
                    font.family: win.monoFamily
                    font.pixelSize: 13
                    Layout.rightMargin: 6
                }


                // Close the window (same as Ctrl+Q: asks about unsaved tabs first).
                Rectangle {
                    id: closeWindowButton
                    objectName: "closeWindowButton"
                    implicitWidth: 32
                    implicitHeight: 32
                    radius: Math.min(4, theme.radius)
                    color: closeWindowMouse.pressed ? Qt.darker(theme.danger, 1.15)
                         : closeWindowMouse.containsMouse ? theme.danger : "transparent"
                    border.width: 1
                    border.color: closeWindowMouse.containsMouse ? theme.danger : win.lineColor
                    Repeater {
                        model: [45, -45]
                        Rectangle {
                            required property int modelData
                            anchors.centerIn: parent
                            width: 14
                            height: 2
                            radius: 1
                            rotation: modelData
                            color: closeWindowMouse.containsMouse ? theme.accentForeground : theme.foreground
                        }
                    }
                    MouseArea {
                        id: closeWindowMouse
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: win.close()
                    }
                    ToolTip.visible: closeWindowMouse.containsMouse
                    ToolTip.delay: 600
                    ToolTip.text: qsTr("Close Shosai (Ctrl+Q)")
                }
            }
        }

        Rectangle {
            id: tabRowArea
            objectName: "tabRow"
            width: parent.width
            height: 38
            color: win.tint(theme.darkerBackground, Math.min(1, prefs.opacity + 0.08))

            Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: 1; color: win.lineColor }

            RowLayout {
                anchors.fill: parent
                anchors.rightMargin: 8
                spacing: 0

                // The open files, one tab each
                ListView {
                    id: tabStrip
                    objectName: "tabStrip"
                    Layout.fillHeight: true
                    Layout.fillWidth: true
                    // Takes the room it needs first; the spacer after "+" only gets what is left.
                    Layout.preferredWidth: contentWidth + 1
                    Layout.maximumWidth: contentWidth + 1
                    orientation: ListView.Horizontal
                    interactive: contentWidth > width
                    clip: true
                    boundsBehavior: Flickable.StopAtBounds
                    model: tabs.items
                    currentIndex: tabs.currentIndex
                    onCurrentIndexChanged: positionViewAtIndex(currentIndex, ListView.Contain)

                    delegate: Rectangle {
                        id: tabCell
                        required property var modelData
                        required property int index
                        readonly property bool current: index === tabs.currentIndex
                        readonly property bool unsaved: modelData.modified
                        // Tabs share the row: each shrinks (down to 110px, names elided) before the row scrolls.
                        width: Math.max(96, Math.min(240, tabCellRow.implicitWidth + 28,
                                                      (tabRowArea.width - 64) / Math.max(1, tabs.count)))
                        height: tabStrip.height
                        color: tabCell.current ? win.tint(theme.background, Math.min(1, prefs.opacity + 0.1))
                                               : tabMouse.containsMouse ? win.tint(theme.lighterBackground, 0.5) : "transparent"

                        Rectangle { width: 1; height: parent.height; color: theme.lighterBackground }
                        Rectangle {
                            visible: tabCell.current
                            anchors.bottom: parent.bottom
                            width: parent.width
                            height: 2
                            color: theme.accent
                        }

                        MouseArea {
                            id: tabMouse
                            anchors.fill: parent
                            hoverEnabled: true
                            acceptedButtons: Qt.LeftButton | Qt.MiddleButton | Qt.RightButton
                            onClicked: (mouse) => {
                                if (mouse.button === Qt.MiddleButton)
                                    win.closeTab(tabCell.index)
                                else if (mouse.button === Qt.RightButton) {
                                    win.tabMenuIndex = tabCell.index
                                    tabMenu.popup(tabCell, mouse.x, mouse.y)
                                }
                                else
                                    tabs.currentIndex = tabCell.index
                            }
                        }

                        RowLayout {
                            id: tabCellRow
                            anchors.verticalCenter: parent.verticalCenter
                            anchors.left: parent.left
                            anchors.right: parent.right
                            anchors.leftMargin: 14
                            anchors.rightMargin: 6
                            spacing: 8
                            Rectangle {
                                Layout.preferredWidth: 10
                                Layout.preferredHeight: 10
                                radius: 5
                                color: tabCell.unsaved ? theme.accent : "transparent"
                                border.width: 2
                                border.color: tabCell.unsaved ? theme.accent : win.tint(win.subtle, 0.6)
                            }
                            Text {
                                Layout.fillWidth: true
                                Layout.maximumWidth: 170
                                text: tabCell.modelData.fileName
                                color: tabCell.current ? theme.foreground : win.subtle
                                elide: Text.ElideMiddle
                                font.pixelSize: 15
                                font.weight: tabCell.current ? Font.Bold : Font.Normal
                            }
                            // Close (Ctrl+W); always there on the current tab, on hover for the others.
                            Rectangle {
                                objectName: "tabClose"
                                Layout.preferredWidth: 20
                                Layout.preferredHeight: 20
                                radius: 4
                                opacity: tabCell.current || tabMouse.containsMouse || closeMouse.containsMouse ? 1 : 0
                                color: closeMouse.containsMouse ? win.tint(theme.lighterBackground, 0.9) : "transparent"
                                Text {
                                    anchors.centerIn: parent
                                    text: "✕"
                                    color: closeMouse.containsMouse ? theme.foreground : win.subtle
                                    font.pixelSize: 13
                                }
                                MouseArea {
                                    id: closeMouse
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    onClicked: win.closeTab(tabCell.index)
                                }
                            }
                        }
                    }
                }


                Rectangle { Layout.preferredWidth: 1; Layout.fillHeight: true; color: win.lineColor }

                // New tab
                Rectangle {
                    Layout.preferredWidth: 36
                    Layout.fillHeight: true
                    color: newTabMouse.containsMouse ? win.tint(theme.lighterBackground, 0.5) : "transparent"
                    Rectangle { anchors.centerIn: parent; width: 14; height: 2; color: newTabMouse.containsMouse ? theme.accent : win.subtle }
                    Rectangle { anchors.centerIn: parent; width: 2; height: 14; color: newTabMouse.containsMouse ? theme.accent : win.subtle }
                    MouseArea {
                        id: newTabMouse
                        anchors.fill: parent
                        hoverEnabled: true
                        onClicked: win.newDocument()
                    }
                    ToolTip.visible: newTabMouse.containsMouse
                    ToolTip.delay: 600
                    ToolTip.text: qsTr("New file in this folder (Ctrl+T)")
                }

                Item { Layout.fillWidth: true }
            }
        }
    }

    // ───────────────────────────── body ─────────────────────────────

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        // Find bar
        Rectangle {
            id: findBar
            Layout.fillWidth: true
            visible: win.findOpen
            Layout.preferredHeight: visible ? (win.replaceOpen ? 84 : 46) : 0
            color: win.panelColor

            Rectangle {
                anchors.bottom: parent.bottom
                width: parent.width
                height: 1
                color: theme.lighterBackground
            }

            ColumnLayout {
                anchors.fill: parent
                anchors.leftMargin: 10
                anchors.rightMargin: 10
                anchors.topMargin: 7
                anchors.bottomMargin: 7
                spacing: 6

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 6

                    TextField {
                        id: findField
                        Text {
                            anchors.verticalCenter: parent.verticalCenter
                            x: 10
                            visible: findField.text.length === 0
                            text: backend.editMode ? qsTr("Find…") : qsTr("Find in the file…")
                            color: win.subtle
                            font: findField.font
                        }
                        objectName: "findField"
                        Layout.fillWidth: true
                        Layout.maximumWidth: 420
                        Layout.preferredHeight: 32
                                                font.family: win.monoFamily
                        font.pixelSize: 13
                        selectByMouse: true
                        leftPadding: 10
                        topPadding: 0
                        bottomPadding: 0
                        verticalAlignment: TextInput.AlignVCenter
                        color: theme.foreground
                        placeholderTextColor: win.subtle
                        background: Rectangle {
                            radius: Math.min(6, theme.radius)
                            color: win.tint(theme.background, 0.8)
                            border.width: 1
                            border.color: findField.activeFocus ? theme.accent : theme.lighterBackground
                        }
                        onTextChanged: if (backend.editMode) findTimer.restart()
                        Keys.onReturnPressed: (event) => {
                            if (event.modifiers & Qt.ShiftModifier) win.findPrevious()
                            else win.findNext()
                        }
                        Keys.onEnterPressed: win.findNext()
                        Keys.onEscapePressed: win.closeFind()
                    }

                    FlatButton {
                        visible: backend.editMode
                        label: "↑"
                        tip: qsTr("Previous match (Shift+Enter)")
                        active: win.matches.length > 0
                        onClicked: win.findPrevious()
                    }
                    FlatButton {
                        visible: backend.editMode
                        label: "↓"
                        tip: qsTr("Next match (Enter)")
                        active: win.matches.length > 0
                        onClicked: win.findNext()
                    }
                    FlatButton {
                        label: "Aa"
                        tip: qsTr("Match case")
                        toggled: win.caseSensitive
                        onClicked: { win.caseSensitive = !win.caseSensitive; if (backend.editMode) win.recomputeMatches() }
                    }
                    FlatButton {
                        label: "ab|"
                        tip: qsTr("Whole words")
                        toggled: win.wholeWord
                        onClicked: { win.wholeWord = !win.wholeWord; if (backend.editMode) win.recomputeMatches() }
                    }
                    FlatButton {
                        visible: !backend.editMode
                        label: qsTr("Find")
                        active: backend.hasFile && !backend.finding
                        onClicked: win.runFind()
                    }
                    FlatButton {
                        visible: !backend.editMode
                        label: qsTr("Mark all matches")
                        active: backend.matchCount > 0
                        onClicked: backend.markAllMatches()
                    }
                    FlatButton {
                        objectName: "bookmarkAllButton"
                        visible: backend.editMode
                        label: qsTr("Bookmark all")
                        tip: qsTr("Bookmark every line that contains this (Ctrl+Shift+B)")
                        active: win.matches.length > 0
                        onClicked: win.bookmarkAllMatches()
                    }
                    FlatButton {
                        visible: backend.editMode
                        label: win.replaceOpen ? qsTr("Hide replace") : qsTr("Replace…")
                        onClicked: {
                            win.replaceOpen = !win.replaceOpen
                            if (win.replaceOpen) replaceField.forceActiveFocus()
                        }
                    }

                    Text {
                        Layout.leftMargin: 6
                        text: backend.editMode
                            ? (findField.text.length === 0 ? ""
                               : win.matches.length === 0 ? qsTr("No matches")
                               : (win.matchIndex >= 0 ? (win.matchIndex + 1) + " / " : "") + win.matches.length.toLocaleString(Qt.locale("en_US"), "f", 0)
                                 + (win.matches.length >= 100000 ? "+" : ""))
                            : backend.finding ? qsTr("Searching…")
                            : backend.totalMatches > 0
                                ? qsTr("%1 matches").arg(backend.totalMatches.toLocaleString(Qt.locale("en_US"), "f", 0))
                                : ""
                        color: findField.text.length > 0 && backend.editMode && win.matches.length === 0 ? theme.danger : win.subtle
                        font.family: win.monoFamily
                        font.pixelSize: 13
                    }

                    Item { Layout.fillWidth: true }

                    FlatButton {
                        visible: !backend.editMode
                        label: qsTr("Results")
                        toggled: win.resultsOpen
                        onClicked: win.resultsOpen = !win.resultsOpen
                    }
                    FlatButton {
                        label: "×"
                        tip: qsTr("Close (Esc)")
                        onClicked: win.closeFind()
                    }
                }

                RowLayout {
                    Layout.fillWidth: true
                    visible: win.replaceOpen
                    spacing: 6

                    TextField {
                        id: replaceField
                        Text {
                            anchors.verticalCenter: parent.verticalCenter
                            x: 10
                            visible: replaceField.text.length === 0
                            text: qsTr("Replace with…")
                            color: win.subtle
                            font: replaceField.font
                        }
                        Layout.fillWidth: true
                        Layout.maximumWidth: 420
                        Layout.preferredHeight: 32
                                                font.family: win.monoFamily
                        font.pixelSize: 13
                        selectByMouse: true
                        leftPadding: 10
                        topPadding: 0
                        bottomPadding: 0
                        verticalAlignment: TextInput.AlignVCenter
                        color: theme.foreground
                        placeholderTextColor: win.subtle
                        background: Rectangle {
                            radius: Math.min(6, theme.radius)
                            color: win.tint(theme.background, 0.8)
                            border.width: 1
                            border.color: replaceField.activeFocus ? theme.accent : theme.lighterBackground
                        }
                        Keys.onReturnPressed: win.replaceOne()
                        Keys.onEnterPressed: win.replaceOne()
                        Keys.onEscapePressed: win.closeFind()
                    }
                    FlatButton {
                        label: qsTr("Replace")
                        active: win.matches.length > 0
                        onClicked: win.replaceOne()
                    }
                    FlatButton {
                        label: qsTr("Replace all")
                        active: win.matches.length > 0
                        onClicked: win.replaceAll()
                    }
                    Item { Layout.fillWidth: true }
                }
            }
        }

        Timer {
            id: findTimer
            // Search as you type: almost at once on normal files, a little later on very long ones.
            interval: win.editor.length > 2000000 ? 120 : 40
            onTriggered: win.recomputeMatches()
        }
        Timer {
            id: findOpenTimer
            interval: 16
            onTriggered: win.recomputeMatches()
        }

        RowLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 0

            Item {
                id: contentArea
                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true

                // ───────── editor ─────────
                Item {
                    id: editorPane
                    visible: backend.editMode && win.showSource
                    x: 0
                    width: contentArea.width
                    height: contentArea.height

                    // One editor per tab, kept alive: switching tabs shows an editor that is already laid
                    // out, so it is instant on any size (handing one editor another document re-lays out
                    // the whole file: seconds on 8 MB).
                    Repeater {
                        id: editorRepeater
                        model: tabs

                        delegate: Item {
                            id: view
                            required property QtObject tab
                            readonly property bool isCurrent: view.tab === win.backend
                            readonly property Item editorItem: editor
                            readonly property Item lineNumbersItem: lineNumbers
                            readonly property Item scrollerItem: scroller
                            property string indent: "    "
                            // One past the last line on screen (the end of the file when it is shorter).
                            function lastShownLine(h) {
                                var line = lineNumbers.lineAtY(h)
                                return line < 0 ? lineNumbers.lineCount : line + 1
                            }
                            anchors.fill: parent
                            // Hidden by opacity, not visibility: a hidden editor drops its drawn text and
                            // rebuilds all of it when shown again (seconds on a long file).
                            opacity: view.isCurrent ? 1 : 0
                            z: view.isCurrent ? 1 : 0
                            enabled: view.isCurrent

                            Component.onCompleted: {
                                tabs.attach(editor.textDocument, view.tab)
                                // They connected to the editor's first (empty) document; point them at the tab's.
                                lineNumbers.document = null
                                lineNumbers.document = editor.textDocument
                            }

                            // A file was read into this tab: show it from the top.
                            Connections {
                                target: view.tab
                                function onEditorTextReady() {
                                    var text = view.tab.takeEditorText()
                                    // The tab's highlighter colours it as it arrives: about half a second for 6 MB, once.
                                    editor.text = text
                                    view.indent = win.detectIndent(text, view.tab.language)
                                    view.tab.markSaved()
                                    editor.cursorPosition = 0
                                    editor.deselect()
                                    scroller.contentItem.contentY = 0
                                    scroller.contentItem.contentX = 0
                                    if (view.isCurrent)
                                        win.afterLoad()
                                }
                            }

                            Rectangle {
                                id: gutter
                                visible: prefs.lineNumbers
                                width: visible ? Math.max(3, String(lineNumbers.lineCount).length) * editorMetrics.averageCharacterWidth + 30 : 0
                                height: parent.height
                                color: win.panelColor

                                // A click in the gutter bookmarks that line; Ctrl+click marks it and a
                                // later Shift+click selects every line from the marked one to there.
                                MouseArea {
                                    anchors.fill: parent
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: (mouse) => {
                                        var line = lineNumbers.lineAtY(mouse.y)
                                        if ((mouse.modifiers & Qt.ControlModifier) && (mouse.modifiers & Qt.ShiftModifier)) {
                                            win.lineAnchor = win.lineAnchor >= 0 ? win.lineAnchor : lineNumbers.currentLine
                                            win.selectToLineAnchor(line)
                                        } else if (mouse.modifiers & Qt.ControlModifier) {
                                            editor.cursorPosition = lineNumbers.positionOfLine(line)
                                            editor.forceActiveFocus()
                                            win.markLineAnchor(line)
                                        } else if (mouse.modifiers & Qt.ShiftModifier) {
                                            if (win.lineAnchor < 0)
                                                win.markLineAnchor(lineNumbers.currentLine)
                                            win.selectToLineAnchor(line)
                                        } else {
                                            win.toggleBookmark(line)
                                        }
                                    }
                                }

                                LineNumbers {
                                    id: lineNumbers
                                    anchors.fill: parent
                                    document: editor.textDocument
                                    contentY: scroller.contentItem.contentY
                                    topPadding: editor.topPadding
                                    font.family: win.monoFamily
                                    font.pixelSize: Math.max(8, prefs.fontSize - 1)
                                    color: win.subtle
                                    currentColor: theme.foreground
                                    markerColor: theme.accent
                                    cursorPosition: editor.cursorPosition
                                    selectionStart: editor.selectionStart
                                    selectionEnd: editor.selectionEnd
                                    selectionColor: editor.selectionColor
                                }

                                Rectangle {
                                    anchors.right: parent.right
                                    width: 1
                                    height: parent.height
                                    color: win.tint(theme.lighterBackground, 0.8)
                                }
                            }

                            ScrollView {
                                id: scroller
                                anchors.left: gutter.right
                                anchors.right: parent.right
                                anchors.top: parent.top
                                anchors.bottom: parent.bottom
                                ScrollBar.horizontal.policy: prefs.wrap ? ScrollBar.AlwaysOff : ScrollBar.AsNeeded

                                TextArea {
                                    id: editor
                                    objectName: "editor"
                                    textFormat: TextEdit.PlainText
                                    wrapMode: prefs.wrap ? TextEdit.Wrap : TextEdit.NoWrap
                                    font.family: win.monoFamily
                                    font.pixelSize: prefs.fontSize
                                    font.features: { "liga": 0, "calt": 0 }
                                    color: theme.foreground
                                    selectionColor: win.tint(theme.accent, 0.3)
                                    selectedTextColor: theme.foreground
                                    selectByMouse: true
                                    persistentSelection: true
                                    leftPadding: 14
                                    rightPadding: 14
                                    topPadding: 10
                                    bottomPadding: 12
                                    tabStopDistance: editorMetrics.averageCharacterWidth * 4
                                    background: null
                                            Material.accent: theme.accent

                                    // The current line, under the text.
                                    Rectangle {
                                        z: -1
                                        visible: view.isCurrent && prefs.highlightLine && editor.activeFocus && editor.selectionStart === editor.selectionEnd
                                        x: 0
                                        y: editor.cursorRectangle.y
                                        width: Math.max(editor.width, scroller.width)
                                        height: editor.cursorRectangle.height
                                        color: win.tint(theme.lighterBackground, 0.55)
                                    }

                                    // Search matches on screen, under the text.
                                    Repeater {
                                        model: view.isCurrent ? win.visibleMatches : []
                                        Rectangle {
                                            required property var modelData
                                            z: -1
                                            x: modelData.x
                                            y: modelData.y
                                            width: modelData.w
                                            height: modelData.h
                                            radius: 2
                                            color: win.tint(theme.accent, 0.35)
                                        }
                                    }

                                    Text {
                                        visible: editor.length === 0 && !editor.preeditText
                                        x: editor.leftPadding
                                        y: editor.topPadding
                                        text: qsTr("Start typing, or drop a file here.   Ctrl+O opens a file, F1 lists every shortcut.")
                                        color: win.subtle
                                        font: editor.font
                                    }

                                    Keys.onPressed: (event) => {
                                        // Copy, cut and paste as plain text in C++: Qt's own path builds a rich
                                        // copy of the selection, which takes seconds on a big file.
                                        if (event.matches(StandardKey.Copy)) {
                                            win.copySelection(false)
                                            event.accepted = true
                                        } else if (event.matches(StandardKey.Cut)) {
                                            win.copySelection(true)
                                            event.accepted = true
                                        } else if (event.matches(StandardKey.Paste)) {
                                            win.pastePlain()
                                            event.accepted = true
                                        } else if (event.key === Qt.Key_Tab && !(event.modifiers & (Qt.ControlModifier | Qt.AltModifier))) {
                                            if (win.selectionSpansLines()) win.indentLines(false)
                                            else {
                                                if (editor.selectionEnd > editor.selectionStart)
                                                    editor.remove(editor.selectionStart, editor.selectionEnd)
                                                editor.insert(editor.cursorPosition, win.indentUnit)
                                            }
                                            event.accepted = true
                                        } else if (event.key === Qt.Key_Backtab) {
                                            win.indentLines(true)
                                            event.accepted = true
                                        } else if ((event.key === Qt.Key_Return || event.key === Qt.Key_Enter)
                                                   && !(event.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.ShiftModifier))) {
                                            win.newlineWithIndent()
                                            event.accepted = true
                                        }
                                    }

                                    onContentHeightChanged: if (win.findOpen) visibleMatchTimer.restart()
                                    onContentWidthChanged: if (win.findOpen) visibleMatchTimer.restart()

                                    onTextChanged: {
                                        win.lineAnchor = -1
                                        if (win.bookmarkCount > 0)
                                            bookmarkTimer.restart()
                                        if (win.showPreview)
                                            previewTimer.restart()
                                        if (win.findOpen && findField.text.length > 0)
                                            findTimer.restart()
                                    }

                                    TapHandler {
                                        acceptedButtons: Qt.RightButton
                                        onTapped: contextMenu.popup()
                                    }

                                    // Ctrl+click marks a line; Shift+click then selects whole lines from it to
                                    // the clicked one (without a mark, Shift+click extends as usual).
                                    TapHandler {
                                        acceptedModifiers: Qt.ControlModifier
                                        onTapped: (point) => win.markLineAnchor(lineNumbers.lineOfPosition(editor.positionAt(point.position.x, point.position.y)))
                                    }
                                    TapHandler {
                                        acceptedModifiers: Qt.ShiftModifier
                                        // After the text box's own release handling, which would set its partial selection back.
                                        onTapped: (point) => {
                                            var line = lineNumbers.lineOfPosition(editor.positionAt(point.position.x, point.position.y))
                                            Qt.callLater(win.selectToLineAnchor, line)
                                        }
                                    }
                                    // Ctrl+Shift+click: whole lines from the cursor's line to the clicked one, in one
                                    // click. Clicking again re-aims from the same first line.
                                    TapHandler {
                                        property int fromLine: -1
                                        acceptedModifiers: Qt.ControlModifier | Qt.ShiftModifier
                                        // Read on press, before the text box moves the cursor.
                                        onPressedChanged: if (pressed) fromLine = win.lineAnchor >= 0 ? win.lineAnchor : lineNumbers.currentLine
                                        onTapped: (point) => {
                                            var line = lineNumbers.lineOfPosition(editor.positionAt(point.position.x, point.position.y))
                                            win.lineAnchor = fromLine
                                            Qt.callLater(win.selectToLineAnchor, line)
                                        }
                                    }
                                    TapHandler {
                                        acceptedModifiers: Qt.NoModifier
                                        onTapped: win.lineAnchor = -1
                                    }
                                }

                                Connections {
                                    target: scroller.contentItem
                                    function onContentYChanged() { if (win.findOpen) visibleMatchTimer.restart() }
                                    function onContentXChanged() { if (win.findOpen) visibleMatchTimer.restart() }
                                    function onHeightChanged() { if (win.findOpen) visibleMatchTimer.restart() }
                                }
                                Timer {
                                    id: bookmarkTimer
                                    interval: 300
                                    onTriggered: win.refreshBookmarks()
                                }
                                Timer {
                                    id: visibleMatchTimer
                                    interval: 16
                                    onTriggered: win.updateVisibleMatches()
                                }

                                WheelHandler {
                                    acceptedModifiers: Qt.ControlModifier
                                    onWheel: (event) => win.zoom(event.angleDelta.y > 0 ? 1 : -1)
                                }
                            }
                        }
                    }


                    // The palette only (for the Markdown preview); each tab colours its own document
                    // with its own highlighter (Backend::highlighter), so a tab switch costs nothing.
                    SyntaxHighlighter {
                        id: highlighter
                        language: backend.language
                        theme: win.themeRef
                        vivid: prefs.vivid
                        active: false
                    }
                    Binding { target: tabs; property: "theme"; value: win.themeRef }
                    Binding { target: tabs; property: "vivid"; value: prefs.vivid }
                    Binding { target: tabs; property: "autoSave"; value: prefs.autoSave }
                }

                // ───────── markdown preview ─────────
                Item {
                    id: previewPane
                    visible: win.showPreview
                    x: 0
                    width: contentArea.width
                    height: contentArea.height

                    property string source: ""
                    property var styleMap: ({})

                    // Shows the current document at once, so a tab switch, a freshly opened (even empty)
                    // file or a flip from source never leaves the previous file's render on screen.
                    function refresh() {
                        previewTimer.stop()
                        previewPane.source = win.showPreview ? editor.text : ""
                    }

                    function refreshStyle() {
                        previewPane.styleMap = {
                            foreground: theme.foreground,
                            muted: win.subtle.toString(),
                            accent: theme.accent,
                            heading2: highlighter.colorOf("heading2"),
                            heading3: highlighter.colorOf("heading3"),
                            code: highlighter.colorOf("string"),
                            codeBackground: Qt.tint(theme.darkerBackground, win.tint(theme.background, 0.25)).toString(),
                            link: highlighter.colorOf("function"),
                            quote: highlighter.colorOf("quote"),
                            border: theme.lighterBackground,
                            fontSize: Math.round(prefs.fontSize * 1.1),
                            fontFamily: "sans-serif",
                            monoFamily: win.monoFamily
                        }
                    }

                    Timer {
                        id: previewTimer
                        interval: editor.length > 300000 ? 1200 : 200
                        onTriggered: if (win.showPreview) previewPane.source = editor.text
                    }

                    // After the highlighter has rebuilt its palette.
                    Connections {
                        target: theme
                        function onChanged() { Qt.callLater(previewPane.refreshStyle) }
                    }
                    Connections {
                        target: prefs
                        function onVividChanged() { Qt.callLater(previewPane.refreshStyle) }
                        function onFontSizeChanged() { Qt.callLater(previewPane.refreshStyle) }
                    }
                    Component.onCompleted: refreshStyle()
                    onVisibleChanged: refresh()

                    Flickable {
                        id: previewFlick
                        anchors.fill: parent
                        contentWidth: width
                        contentHeight: Math.max(height, markdownView.contentHeight)
                        boundsBehavior: Flickable.StopAtBounds
                        clip: true
                        ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

                        MarkdownView {
                            id: markdownView
                            objectName: "markdownView"
                            y: previewFlick.contentY
                            width: previewFlick.width
                            height: previewFlick.height
                            contentY: previewFlick.contentY
                            markdown: previewPane.source
                            style: previewPane.styleMap
                            baseUrl: backend.fileFolderUrl
                            onLinkActivated: (link) => {
                                if (/^[a-z][a-z0-9+.-]*:/i.test(link))
                                    Qt.openUrlExternally(link)
                                else if (link.charAt(0) === "#")
                                    return
                                else if (/\.(md|markdown|txt)$/i.test(link) && backend.fileFolderUrl.length > 0)
                                    win.openPath(decodeURIComponent((backend.fileFolderUrl + link).replace("file://", "")))
                                else if (backend.fileFolderUrl.length > 0)
                                    Qt.openUrlExternally(backend.fileFolderUrl + link)
                            }
                        }
                    }
                }

                // ───────── large-file view ─────────
                Item {
                    id: bigArea
                    anchors.fill: parent
                    visible: !backend.editMode
                    focus: !backend.editMode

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

                    Rectangle {
                        visible: backend.hasFile
                        width: win.gutterWidth
                        height: parent.height
                        color: win.tint(theme.darkerBackground, Math.min(1, prefs.opacity * 0.7))
                    }

                    Rectangle {
                        visible: backend.hasFile
                        x: win.gutterWidth
                        width: 1
                        height: parent.height
                        color: theme.lighterBackground
                    }

                    ListView {
                        id: list
                        anchors.fill: parent
                        model: backend.model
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
                            required property int index
                            required property var model
                            width: list.width
                            height: win.rowHeight

                            Rectangle {
                                anchors.fill: parent
                                color: rowItem.index === win.currentLine ? win.tint(theme.selection, 0.9) : "transparent"
                            }

                            Rectangle {
                                x: 5
                                y: (parent.height - 7) / 2
                                width: 7
                                height: 7
                                radius: 3.5
                                color: theme.accent
                                visible: rowItem.model.marked
                            }

                            Text {
                                x: 0
                                width: win.gutterWidth - 12
                                height: parent.height
                                horizontalAlignment: Text.AlignRight
                                verticalAlignment: Text.AlignVCenter
                                text: rowItem.model.number
                                color: rowItem.index === win.currentLine ? theme.accent : win.subtle
                                font.family: win.monoFamily
                                font.pixelSize: 13
                            }

                            Text {
                                x: win.gutterWidth + 10 - win.hOffset
                                height: parent.height
                                verticalAlignment: Text.AlignVCenter
                                text: rowItem.model.text
                                color: theme.foreground
                                font.family: win.monoFamily
                                font.pixelSize: 13
                                textFormat: Text.PlainText
                            }

                            MouseArea {
                                anchors.fill: parent
                                onClicked: {
                                    win.currentLine = rowItem.index
                                    bigArea.forceActiveFocus()
                                }
                            }
                        }
                    }

                    // Nothing open (an index was cancelled or failed)
                    Column {
                        visible: !backend.hasFile && !backend.busy
                        anchors.centerIn: parent
                        spacing: 14

                        Text {
                            anchors.horizontalCenter: parent.horizontalCenter
                            text: qsTr("Drop a text file here")
                            color: theme.foreground
                            font.pixelSize: 20
                        }
                        Text {
                            anchors.horizontalCenter: parent.horizontalCenter
                            text: qsTr("10 GB and 20 GB files open in seconds, without loading them into memory.")
                            color: win.subtle
                            font.pixelSize: 13
                        }
                        Row {
                            anchors.horizontalCenter: parent.horizontalCenter
                            spacing: 8
                            FlatButton {
                                label: qsTr("New document")
                                onClicked: win.newDocument()
                            }
                            FlatButton {
                                label: qsTr("Open a file")
                                primary: true
                                onClicked: win.openPicker()
                            }
                        }
                    }
                }

                DropArea {
                    anchors.fill: parent
                    onDropped: (drop) => {
                        if (!drop.hasUrls || drop.urls.length === 0)
                            return
                        var paths = []
                        for (var i = 0; i < drop.urls.length; ++i) {
                            var path = drop.urls[i].toString()
                            if (path.startsWith("file://"))
                                path = path.substring(7)
                            paths.push(decodeURIComponent(path))
                        }
                        tabs.openPaths(paths)
                    }
                }
            }

            // Search results (large-file view)
            Rectangle {
                visible: win.resultsOpen && !backend.editMode
                Layout.preferredWidth: visible ? 340 : 0
                Layout.fillHeight: true
                color: win.panelColor

                ColumnLayout {
                    anchors.fill: parent
                    spacing: 0

                    RowLayout {
                        Layout.fillWidth: true
                        Layout.margins: 8
                        Text {
                            text: backend.matchesTruncated
                                ? qsTr("First %1 of %2 matches").arg(backend.matchCount)
                                      .arg(backend.totalMatches.toLocaleString(Qt.locale("en_US"), "f", 0))
                                : qsTr("%1 matches").arg(backend.totalMatches.toLocaleString(Qt.locale("en_US"), "f", 0))
                            color: win.subtle
                            font.pixelSize: 13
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
                            id: resultRow
                            required property int index
                            width: resultList.width
                            height: 34

                            Rectangle {
                                anchors.fill: parent
                                color: resultPointer.containsMouse ? theme.selection : "transparent"
                            }

                            Text {
                                x: 8
                                width: 70
                                height: parent.height
                                verticalAlignment: Text.AlignVCenter
                                text: backend.matchNumber(resultRow.index).toLocaleString(Qt.locale("en_US"), "f", 0)
                                color: theme.accent
                                font.family: win.monoFamily
                                font.pixelSize: 13
                            }

                            Text {
                                x: 84
                                width: parent.width - 92
                                height: parent.height
                                verticalAlignment: Text.AlignVCenter
                                text: backend.matchText(resultRow.index)
                                color: theme.foreground
                                elide: Text.ElideRight
                                font.family: win.monoFamily
                                font.pixelSize: 13
                            }

                            MouseArea {
                                id: resultPointer
                                anchors.fill: parent
                                hoverEnabled: true
                                onClicked: win.revealLine(backend.matchNumber(resultRow.index) - 1)
                            }
                        }
                    }
                }
            }
        }

        // Bookmarks: the count and what to do with the lines, on their own row above the status bar,
        // so a narrow (half-screen) window never squeezes them into the readouts.
        Rectangle {
            objectName: "bookmarkBar"
            visible: backend.editMode && win.bookmarkCount > 0
            Layout.fillWidth: true
            Layout.preferredHeight: visible ? 38 : 0
            color: win.panelColor
            clip: true

            Rectangle { width: parent.width; height: 1; color: win.lineColor }

            Flickable {
                anchors.fill: parent
                anchors.topMargin: 1
                anchors.leftMargin: 12
                contentWidth: bookmarkRow.implicitWidth
                contentHeight: height
                interactive: contentWidth > width
                boundsBehavior: Flickable.StopAtBounds
                flickableDirection: Flickable.HorizontalFlick

                RowLayout {
                    id: bookmarkRow
                    height: parent.height
                    spacing: 0
                    // Editor bookmarks: the count, then the actions
                    Text {
                        text: win.bookmarkCount === 1 ? qsTr("1 bookmarked")
                                  : qsTr("%1 bookmarked").arg(win.bookmarkCount.toLocaleString(Qt.locale("en_US"), "f", 0))
                        color: theme.accent
                        font.pixelSize: 14
                        font.weight: Font.Bold
                        Layout.rightMargin: 8
                    }
                    FlatButton {
                        objectName: "removeBookmarkedButton"
                        implicitHeight: 28
                        Layout.rightMargin: 4
                        label: qsTr("Remove lines")
                        tip: qsTr("Delete every bookmarked line (Ctrl+Z undoes it)")
                        onClicked: win.removeBookmarked(true)
                    }
                    FlatButton {
                        implicitHeight: 28
                        Layout.rightMargin: 4
                        label: qsTr("Keep only these")
                        tip: qsTr("Delete every line that is NOT bookmarked (Ctrl+Z undoes it)")
                        onClicked: win.removeBookmarked(false)
                    }
                    FlatButton {
                        objectName: "cutBookmarkedButton"
                        implicitHeight: 28
                        Layout.rightMargin: 4
                        label: qsTr("Cut")
                        tip: qsTr("Copy the bookmarked lines, then remove them (Ctrl+Shift+X; Ctrl+Z undoes it)")
                        onClicked: win.cutBookmarked()
                    }
                    FlatButton {
                        implicitHeight: 28
                        Layout.rightMargin: 4
                        label: qsTr("Copy")
                        tip: qsTr("Copy the bookmarked lines")
                        onClicked: backend.copyBookmarkedLines(editor.textDocument)
                    }
                    FlatButton {
                        implicitHeight: 28
                        Layout.rightMargin: 4
                        label: qsTr("Clear")
                        tip: qsTr("Remove the bookmarks, keep the lines")
                        onClicked: win.clearBookmarks()
                    }
                }
            }
        }

        // Status bar: the message, then readout cells
        Rectangle {
            Layout.fillWidth: true
            Layout.preferredHeight: 38
            color: win.panelColor

            Rectangle {
                width: parent.width
                height: 1
                color: win.lineColor
            }

            RowLayout {
                anchors.fill: parent
                anchors.topMargin: 1
                anchors.leftMargin: 12
                anchors.rightMargin: 0
                spacing: 0

                // An error gets a square marker and bold danger text.
                Rectangle {
                    visible: backend.error.length > 0
                    Layout.preferredWidth: 8
                    Layout.preferredHeight: 8
                    Layout.rightMargin: 8
                    color: theme.danger
                }
                Text {
                    objectName: "statusMessage"
                    Layout.fillWidth: true
                    Layout.minimumWidth: 0
                    Layout.preferredWidth: 0
                    clip: true
                    Layout.rightMargin: 12
                    text: backend.error.length > 0 ? backend.error : backend.status
                    color: backend.error.length > 0 ? theme.danger : win.subtle
                    font.pixelSize: 14
                    font.weight: backend.error.length > 0 ? Font.Bold : Font.Normal
                    elide: Text.ElideRight
                }

                StatusItem {
                    visible: backend.editMode && win.hasSelection
                    name: qsTr("Sel")
                    label: win.selectionLength.toLocaleString(Qt.locale("en_US"), "f", 0)
                }
                StatusItem {
                    objectName: "lnColStatus"
                    visible: backend.editMode
                    clickable: true
                    name: qsTr("Ln")
                    label: (lineNumbers.currentLine + 1).toLocaleString(Qt.locale("en_US"), "f", 0)
                    name2: qsTr("Col")
                    label2: String(lineNumbers.currentColumn + 1)
                    onClicked: win.goToOpen = true
                }
                StatusItem {
                    visible: backend.editMode
                    name: qsTr("Lines")
                    label: lineNumbers.lineCount.toLocaleString(Qt.locale("en_US"), "f", 0)
                }
                StatusItem {
                    id: languageStatus
                    visible: backend.editMode
                    clickable: true
                    label: backend.languageName
                    onClicked: languageMenu.popup(languageStatus, 0, -Math.min(languageMenu.implicitHeight, win.height - 120) - 4)
                }
                StatusItem {
                    visible: backend.editMode
                    name: win.indentUnit === "\t" ? "" : qsTr("Spaces")
                    label: win.indentUnit === "\t" ? qsTr("Tabs") : String(win.indentUnit.length)
                }
                StatusItem {
                    objectName: "encodingStatus"
                    visible: backend.editMode
                    label: backend.encoding + " · " + backend.lineEnding
                }
                StatusItem {
                    visible: prefs.fontSize !== 14
                    clickable: true
                    name: qsTr("Zoom")
                    label: Math.round(prefs.fontSize / 14 * 100) + "%"
                    onClicked: win.zoom(0)
                }

                // Large-file marks
                Text {
                    visible: !backend.editMode && backend.markCount > 0
                    text: qsTr("%1 marked").arg(backend.markCount.toLocaleString(Qt.locale("en_US"), "f", 0))
                    color: theme.accent
                    font.family: win.monoFamily
                    font.pixelSize: 13
                    Layout.rightMargin: 4
                }
                FlatButton {
                    visible: !backend.editMode && backend.hasFile
                    implicitHeight: 28
                    label: qsTr("Copy marked")
                    active: backend.markCount > 0 && !backend.busy
                    onClicked: backend.copyMarked()
                }
                FlatButton {
                    visible: !backend.editMode && backend.hasFile
                    implicitHeight: 28
                    label: qsTr("Cut marked")
                    active: backend.markCount > 0 && !backend.busy
                    onClicked: win.confirmCutOpen = true
                }
                FlatButton {
                    visible: !backend.editMode && backend.hasFile
                    implicitHeight: 28
                    label: qsTr("Clear marks")
                    active: backend.markCount > 0 && !backend.busy
                    onClicked: backend.clearMarks()
                }
            }
        }
    }

    // ───────────────────────────── overlays ─────────────────────────────

    // Long-running work
    Rectangle {
        visible: backend.busy
        anchors.fill: parent
        color: Qt.rgba(0, 0, 0, 0.55)
        z: 10
        MouseArea { anchors.fill: parent }

        Rectangle {
            anchors.centerIn: parent
            width: 420
            height: 150
            radius: Math.min(10, theme.radius)
            color: win.popupColor
            border.width: 1
            border.color: theme.lighterBackground

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 18
                spacing: 12

                Text {
                    text: backend.progressText
                    color: theme.foreground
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
                    color: win.subtle
                    font.family: win.monoFamily
                    font.pixelSize: 13
                }

                Item { Layout.fillHeight: true }

                FlatButton {
                    label: qsTr("Cancel")
                    onClicked: backend.cancel()
                }
            }
        }
    }

    // Unsaved changes
    ModalBox {
        visible: win.unsavedOpen
        z: 11
        boxWidth: 480
        boxHeight: 170
        onDismissed: win.unsavedOpen = false

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 20
            spacing: 10

            Text {
                Layout.fillWidth: true
                text: qsTr("Save changes to %1?").arg(backend.fileName)
                color: theme.foreground
                elide: Text.ElideMiddle
                font.pixelSize: 15
            }
            Text {
                Layout.fillWidth: true
                text: qsTr("Your changes will be lost if you don't save them.")
                color: win.subtle
                wrapMode: Text.WordWrap
                font.pixelSize: 13
            }
            Item { Layout.fillHeight: true }
            RowLayout {
                Layout.fillWidth: true
                spacing: 7
                FlatButton {
                    objectName: "dontSaveButton"
                    label: qsTr("Don't save")
                    onClicked: {
                        win.unsavedOpen = false
                        backend.markSaved()
                        var action = win.pendingAction
                        win.pendingAction = null
                        if (action) action()
                    }
                }
                Item { Layout.fillWidth: true }
                FlatButton {
                    label: qsTr("Cancel")
                    onClicked: {
                        win.unsavedOpen = false
                        win.pendingAction = null
                        editor.forceActiveFocus()
                    }
                }
                FlatButton {
                    label: qsTr("Save")
                    primary: true
                    onClicked: {
                        win.unsavedOpen = false
                        var action = win.pendingAction
                        win.pendingAction = null
                        win.save(action)
                    }
                }
            }
        }
    }

    // Save as, when the desktop's dialog is unavailable
    ModalBox {
        visible: win.saveAsOpen
        z: 12
        boxWidth: 520
        boxHeight: 170
        onDismissed: win.saveAsOpen = false
        onVisibleChanged: if (visible) { saveAsField.forceActiveFocus(); saveAsField.selectAll() }

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 20
            spacing: 10

            Text {
                text: qsTr("Save as")
                color: theme.foreground
                font.pixelSize: 15
            }
            TextField {
                id: saveAsField
                Layout.fillWidth: true
                font.family: win.monoFamily
                font.pixelSize: 13
                selectByMouse: true
                color: theme.foreground
                onAccepted: {
                    win.saveAsOpen = false
                    win.finishSaveTo(saveAsField.text)
                }
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                spacing: 7
                FlatButton { label: qsTr("Cancel"); onClicked: win.saveAsOpen = false }
                FlatButton {
                    label: qsTr("Save")
                    primary: true
                    onClicked: {
                        win.saveAsOpen = false
                        win.finishSaveTo(saveAsField.text)
                    }
                }
            }
        }
    }

    // Cut confirmation (large-file view)
    ModalBox {
        visible: win.confirmCutOpen
        z: 11
        boxWidth: 470
        boxHeight: 190
        onDismissed: win.confirmCutOpen = false

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 18
            spacing: 10

            Text {
                text: qsTr("Cut %1 marked lines?").arg(backend.markCount)
                color: theme.foreground
                font.pixelSize: 15
            }
            Text {
                Layout.fillWidth: true
                text: qsTr("The lines are removed from the file. The original is kept next to it as .bak, so nothing is lost.")
                color: win.subtle
                wrapMode: Text.WordWrap
                font.pixelSize: 13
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

    // Rename the file of a tab (right-click a tab, or Ctrl+R): renamed on disk, the tab follows it.
    ModalBox {
        id: renameDialog
        objectName: "renameDialog"
        readonly property var tab: win.renameIndex >= 0 ? tabs.items[win.renameIndex] : null
        visible: win.renameIndex >= 0
        z: 12
        boxWidth: 440
        boxHeight: 170
        onDismissed: { win.renameIndex = -1; win.focusEditor() }
        onVisibleChanged: if (visible && tab) {
            var name = tab.fileName
            renameField.text = name
            renameError.text = ""
            renameField.forceActiveFocus()
            // Select the name without its extension, ready to type over.
            var dot = name.lastIndexOf(".")
            renameField.select(0, dot > 0 ? dot : name.length)
        }

        function accept() {
            if (!tab)
                return
            if (tab.renameFile(renameField.text)) {
                win.renameIndex = -1
                win.focusEditor()
            } else {
                renameError.text = tab.error
            }
        }

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 18
            spacing: 10

            Text {
                text: qsTr("Rename file")
                color: theme.foreground
                font.pixelSize: 14
            }

            TextField {
                id: renameField
                objectName: "renameField"
                Layout.fillWidth: true
                font.family: win.monoFamily
                font.pixelSize: 14
                color: theme.foreground
                selectByMouse: true
                onAccepted: renameDialog.accept()
            }

            Text {
                id: renameError
                Layout.fillWidth: true
                text: ""
                visible: text.length > 0
                color: theme.danger
                font.pixelSize: 13
                elide: Text.ElideRight
            }
            Text {
                visible: !renameError.visible
                text: qsTr("Enter renames it in its folder · Esc cancels")
                color: win.subtle
                font.pixelSize: 13
            }
        }
    }

    // Go to line
    ModalBox {
        visible: win.goToOpen
        z: 12
        boxWidth: 360
        boxHeight: 150
        onDismissed: { win.goToOpen = false; win.focusEditor() }
        onVisibleChanged: if (visible) { goToField.text = ""; goToField.forceActiveFocus() }

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 18
            spacing: 10

            Text {
                text: qsTr("Go to line")
                color: theme.foreground
                font.pixelSize: 14
            }

            TextField {
                id: goToField
                Layout.fillWidth: true
                placeholderText: qsTr("1,000")
                font.family: win.monoFamily
                font.pixelSize: 14
                color: theme.foreground
                onAccepted: {
                    var value = parseInt(goToField.text.replace(/,/g, ""))
                    if (!isNaN(value) && value >= 1) {
                        win.goToOpen = false
                        win.goToLine(value - 1)
                    }
                }
            }

            Text {
                text: qsTr("Line 1 to %1").arg((backend.editMode ? lineNumbers.lineCount : backend.lineCount).toLocaleString(Qt.locale("en_US"), "f", 0))
                color: win.subtle
                font.pixelSize: 13
            }
        }
    }

    // Select lines N to M
    ModalBox {
        id: selectLinesDialog
        visible: win.selectLinesOpen
        z: 12
        boxWidth: 400
        boxHeight: 176
        onDismissed: { win.selectLinesOpen = false; win.focusEditor() }
        onVisibleChanged: if (visible) {
            selectFromField.text = String(lineNumbers.currentLine + 1)
            selectToField.text = ""
            selectLinesError.text = ""
            selectToField.forceActiveFocus()
        }

        function accept() {
            var from = parseInt(selectFromField.text.replace(/,/g, ""))
            var to = parseInt(selectToField.text.replace(/,/g, ""))
            if (isNaN(to))
                to = from
            if (isNaN(from)) {
                selectLinesError.text = qsTr("Type the first line number.")
                selectFromField.forceActiveFocus()
                return
            }
            var error = win.selectLines(from, to)
            if (error.length > 0) {
                selectLinesError.text = error
                return
            }
            win.selectLinesOpen = false
        }

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 18
            spacing: 10

            Text {
                text: qsTr("Select lines")
                color: theme.foreground
                font.pixelSize: 14
            }

            RowLayout {
                Layout.fillWidth: true
                spacing: 10
                TextField {
                    id: selectFromField
                    objectName: "selectFromField"
                    Layout.fillWidth: true
                    inputMethodHints: Qt.ImhDigitsOnly
                    font.family: win.monoFamily
                    font.pixelSize: 14
                    color: theme.foreground
                    KeyNavigation.tab: selectToField
                    onAccepted: selectLinesDialog.accept()
                }
                TextField {
                    id: selectToField
                    objectName: "selectToField"
                    Layout.fillWidth: true
                    inputMethodHints: Qt.ImhDigitsOnly
                    font.family: win.monoFamily
                    font.pixelSize: 14
                    color: theme.foreground
                    KeyNavigation.tab: selectFromField
                    onAccepted: selectLinesDialog.accept()
                }
            }

            Text {
                id: selectLinesError
                Layout.fillWidth: true
                visible: text.length > 0
                color: theme.danger
                font.pixelSize: 13
                elide: Text.ElideRight
            }

            Text {
                visible: selectLinesError.text.length === 0
                text: qsTr("Lines 1 to %1 · Tab switches · Enter selects").arg(lineNumbers.lineCount.toLocaleString(Qt.locale("en_US"), "f", 0))
                color: win.subtle
                font.pixelSize: 13
            }
        }
    }

    // Shortcut help
    ModalBox {
        visible: win.helpOpen
        z: 13
        boxWidth: Math.min(win.width - 60, 860)
        boxHeight: Math.min(win.height - 60, 500)
        onDismissed: { win.helpOpen = false; win.focusEditor() }

        ColumnLayout {
            anchors.fill: parent
            anchors.margins: 22
            spacing: 12

            Text {
                text: qsTr("Shortcuts")
                color: theme.foreground
                font.pixelSize: 16
            }

            GridLayout {
                Layout.fillWidth: true
                columns: 4
                columnSpacing: 16
                rowSpacing: 6

                Repeater {
                    model: [
                        ["Ctrl+N / Ctrl+T", qsTr("New file, in the folder of the one open")],
                        ["Ctrl+W", qsTr("Close tab")],
                        ["Ctrl+R", qsTr("Rename the file (or right-click its tab)")],
                        ["Ctrl+Tab / Ctrl+PgDn", qsTr("Next / previous tab")],
                        ["Ctrl+O", qsTr("Open a file")],
                        ["Ctrl+S", qsTr("Save")],
                        ["Ctrl+Shift+S", qsTr("Save as")],
                        ["Ctrl+Z / Ctrl+Y", qsTr("Undo / redo")],
                        ["Ctrl+X C V", qsTr("Cut, copy, paste")],
                        ["Ctrl+A", qsTr("Select all")],
                        ["Ctrl+F / Ctrl+H", qsTr("Find / replace")],
                        ["Enter / F3", qsTr("Next match")],
                        ["Ctrl+G", qsTr("Go to line")],
                        ["Ctrl+Shift+G", qsTr("Select lines N to M")],
                        ["Ctrl+Shift+click", qsTr("Select every line from the cursor's line to the clicked one")],
                        ["Ctrl+click, Shift+click", qsTr("Select every line between two clicks")],
                        ["Ctrl+/", qsTr("Toggle comment")],
                        ["Ctrl+D", qsTr("Duplicate line")],
                        ["Alt+↑ / Alt+↓", qsTr("Move line")],
                        ["Tab / Shift+Tab", qsTr("Indent / outdent")],
                        ["Ctrl+Shift+A", qsTr("Sort A → Z")],
                        ["Ctrl+Shift+E", qsTr("Sort Z → A")],
                        ["Ctrl+Shift+L", qsTr("Shortest line first")],
                        ["Ctrl+Shift+K", qsTr("Longest line first")],
                        ["Ctrl+Shift+D", qsTr("Remove duplicates")],
                        ["Ctrl+E", qsTr("Markdown source / preview")],
                        ["Alt+Z", qsTr("Word wrap")],
                        ["Ctrl+= / − / 0", qsTr("Zoom")],
                        ["Ctrl+B / Ctrl+Shift+B", qsTr("Bookmark line / all matches")],
                        ["F2 / Shift+F2", qsTr("Next / previous bookmark")],
                        ["Ctrl+Shift+X", qsTr("Cut bookmarked lines")],
                        ["Ctrl+Q", qsTr("Quit")]
                    ]

                    delegate: RowLayout {
                        required property var modelData
                        Layout.columnSpan: 2
                        Layout.fillWidth: true
                        Layout.preferredWidth: 1
                        spacing: 12
                        Text {
                            Layout.preferredWidth: 140
                            text: modelData[0]
                            color: theme.accent
                            font.family: win.monoFamily
                            font.pixelSize: 13
                        }
                        Text {
                            Layout.fillWidth: true
                            text: modelData[1]
                            color: theme.foreground
                            font.pixelSize: 13
                            elide: Text.ElideRight
                        }
                    }
                }
            }

            Text {
                Layout.fillWidth: true
                Layout.topMargin: 6
                text: qsTr("Files up to 8 MB open in the editor. Larger files open in the read-only large-file view, which sorts, de-duplicates and searches files of any size from disk.")
                color: win.subtle
                wrapMode: Text.WordWrap
                font.pixelSize: 13
            }

            Item { Layout.fillHeight: true }

            FlatButton {
                Layout.alignment: Qt.AlignRight
                label: qsTr("Close")
                onClicked: { win.helpOpen = false; win.focusEditor() }
            }
        }
    }
}
