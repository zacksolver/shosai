#pragma once

#include <QHash>
#include <QPointer>
#include <QQuickTextDocument>
#include <QRegularExpression>
#include <QSet>
#include <QSyntaxHighlighter>
#include <QTextCharFormat>
#include <QVariantList>

class Theme;

// Colours the editor's text. Code languages share one small tokenizer
// (comments, strings, numbers, keywords, calls); Markdown, HTML/XML, YAML,
// TOML/INI and diffs have their own line rules. Search matches are NOT painted
// here: re-colouring lines makes the editor lay out the whole document again,
// which stalls on long files. Main.qml draws boxes over the visible matches.
class SyntaxHighlighter : public QSyntaxHighlighter
{
    Q_OBJECT
    Q_PROPERTY(QQuickTextDocument *document READ quickDocument WRITE setQuickDocument NOTIFY documentChanged)
    Q_PROPERTY(QString language READ language WRITE setLanguage NOTIFY languageChanged)
    Q_PROPERTY(QObject *theme READ theme WRITE setTheme NOTIFY themeChanged)
    Q_PROPERTY(bool active READ active WRITE setActive NOTIFY activeChanged)
    Q_PROPERTY(bool vivid READ vivid WRITE setVivid NOTIFY vividChanged)

public:
    explicit SyntaxHighlighter(QObject *parent = nullptr);

    QQuickTextDocument *quickDocument() const { return m_quickDocument; }
    void setQuickDocument(QQuickTextDocument *document);
    // A tab's own document (no QML editor involved): stays attached, so switching tabs
    // never re-colours a whole file.
    void setPlainDocument(QTextDocument *document);
    QString language() const { return m_language; }
    void setLanguage(const QString &language);
    QObject *theme() const;
    void setTheme(QObject *theme);
    bool active() const { return m_active; }
    void setActive(bool active);
    bool vivid() const { return m_vivid; }
    void setVivid(bool vivid);

    // "python", "markdown", … from a file name, and from a shebang when the
    // name says nothing ("deploy" starting with #!/bin/bash is shell).
    static QString languageFor(const QString &fileName, const QString &firstLine = {});
    static QString displayName(const QString &language);
    // [{id, name}], for the language picker in the status bar.
    static QVariantList languageList();
    // "# ", "// ", "-- ", or empty when the language has no line comment.
    static QString lineComment(const QString &language);

    // The colour the current palette gives a kind of token ("keyword",
    // "string", "function", "comment", "heading", "code", "link"), so the
    // Markdown preview uses the same colours as the editor.
    Q_INVOKABLE QString colorOf(const QString &kind) const;

signals:
    void documentChanged();
    void languageChanged();
    void themeChanged();
    void activeChanged();
    void vividChanged();

protected:
    void highlightBlock(const QString &text) override;

private:
    enum Kind {
        Keyword, Type, Constant, String, Number, Comment, Function, Decorator,
        Property, Tag, Attribute, Operator, Escape,
        Heading1, Heading2, Heading3, Bold, Italic, Strike, Code, Link, LinkUrl,
        Quote, ListMarker, Rule, Added, Removed, Section, KindCount
    };

    void rebuildFormats();
    void attach();
    void highlightCode(const QString &text);
    void highlightMarkdown(const QString &text);
    void highlightMarkup(const QString &text);
    void highlightYaml(const QString &text);
    void highlightIni(const QString &text);
    void highlightDiff(const QString &text);
    void highlightMarkdownInline(const QString &text, int from, int to);
    void paint(int start, int length, Kind kind);

    QPointer<QQuickTextDocument> m_quickDocument;
    QPointer<QTextDocument> m_plainDocument;
    QPointer<Theme> m_theme;
    QString m_language;
    bool m_active = true;
    bool m_vivid = true;
    QTextCharFormat m_formats[KindCount];

    struct Rules
    {
        QSet<QString> keywords, types, constants;
        QString lineComment, lineComment2, blockStart, blockEnd;
        bool tripleQuotes = false;
        bool backtickStrings = false;
        bool singleQuoteStrings = true;
        bool decorators = false;
        bool dollarVariables = false;
        bool keysBeforeColon = false;
        bool caseInsensitive = false;
        bool capitalizedTypes = true;
    };
    Rules m_rules;
};
