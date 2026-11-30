#include "syntaxhighlighter.h"

#include "theme.h"

#include <QFileInfo>
#include <QFont>
#include <QStringView>
#include <QTextBlock>
#include <QTextDocument>

namespace {

QSet<QString> words(const char *list)
{
    QSet<QString> set;
    for (const QString &word : QString::fromLatin1(list).split(QLatin1Char(' '), Qt::SkipEmptyParts))
        set.insert(word);
    return set;
}

struct LanguageInfo
{
    const char *id;
    const char *name;
};

// The order is the order of the picker in the status bar.
const LanguageInfo kLanguages[] = {
    {"plain", "Plain text"},
    {"markdown", "Markdown"},
    {"python", "Python"},
    {"javascript", "JavaScript"},
    {"typescript", "TypeScript"},
    {"json", "JSON"},
    {"html", "HTML / XML"},
    {"css", "CSS"},
    {"shell", "Shell"},
    {"c", "C"},
    {"cpp", "C++"},
    {"csharp", "C#"},
    {"java", "Java"},
    {"kotlin", "Kotlin"},
    {"go", "Go"},
    {"rust", "Rust"},
    {"swift", "Swift"},
    {"php", "PHP"},
    {"ruby", "Ruby"},
    {"lua", "Lua"},
    {"sql", "SQL"},
    {"qml", "QML"},
    {"yaml", "YAML"},
    {"toml", "TOML / INI"},
    {"makefile", "Makefile"},
    {"dockerfile", "Dockerfile"},
    {"diff", "Diff"},
};

const char *kCKeywords =
    "auto break case const continue default do else enum extern for goto if inline register restrict "
    "return sizeof static struct switch typedef union volatile while _Alignas _Atomic _Bool _Generic "
    "_Noreturn _Static_assert _Thread_local";
const char *kCTypes =
    "void char short int long float double signed unsigned bool size_t ssize_t int8_t int16_t int32_t "
    "int64_t uint8_t uint16_t uint32_t uint64_t intptr_t uintptr_t FILE wchar_t";
const char *kCppKeywords =
    "alignas alignof and asm break case catch class co_await co_return co_yield concept const consteval "
    "constexpr constinit const_cast continue decltype default delete do dynamic_cast else enum explicit "
    "export extern final for friend goto if inline mutable namespace new noexcept not operator or "
    "override private protected public reinterpret_cast requires return sizeof static static_assert "
    "static_cast struct switch template this thread_local throw try typedef typeid typename union using "
    "virtual volatile while signals slots emit Q_OBJECT Q_PROPERTY Q_INVOKABLE";
const char *kCppTypes =
    "void char char8_t char16_t char32_t short int long float double signed unsigned bool auto size_t "
    "int8_t int16_t int32_t int64_t uint8_t uint16_t uint32_t uint64_t wchar_t qint64 qreal";
const char *kJsKeywords =
    "async await break case catch class const continue debugger default delete do else export extends "
    "finally for from function get if import in instanceof let new of return set static super switch "
    "this throw try typeof var void while with yield as";
const char *kTsExtra =
    "abstract declare enum implements interface keyof namespace private protected public readonly type "
    "satisfies is infer module";
const char *kTsTypes = "any boolean never number object string symbol unknown bigint void";
const char *kJsConstants = "true false null undefined NaN Infinity";
const char *kPyKeywords =
    "and as assert async await break class continue def del elif else except finally for from global "
    "if import in is lambda nonlocal not or pass raise return try while with yield match case";
const char *kPyConstants = "True False None self cls __name__ __main__ __init__ __file__";
const char *kPyTypes =
    "int float str bool list dict set tuple bytes bytearray object type range complex frozenset "
    "Exception ValueError TypeError KeyError IndexError RuntimeError print len open isinstance super "
    "enumerate zip map filter sorted reversed min max sum abs any all input";
const char *kShellKeywords =
    "if then else elif fi case esac for while until do done in function select time return exit break "
    "continue local export readonly declare unset shift source alias set trap eval exec";
const char *kShellBuiltins =
    "echo printf cd pwd test read cat grep sed awk cut sort uniq tr head tail ls cp mv rm mkdir touch "
    "chmod chown find xargs curl wget git sudo pacman systemctl true false";
const char *kRustKeywords =
    "as async await break const continue crate dyn else enum extern fn for if impl in let loop match mod "
    "move mut pub ref return self Self static struct super trait type unsafe use where while macro_rules";
const char *kRustTypes =
    "i8 i16 i32 i64 i128 isize u8 u16 u32 u64 u128 usize f32 f64 bool char str String Vec Option Result "
    "Box Rc Arc HashMap HashSet";
const char *kRustConstants = "true false None Some Ok Err";
const char *kGoKeywords =
    "break case chan const continue default defer else fallthrough for func go goto if import interface "
    "map package range return select struct switch type var";
const char *kGoTypes =
    "bool byte complex64 complex128 error float32 float64 int int8 int16 int32 int64 rune string uint "
    "uint8 uint16 uint32 uint64 uintptr any";
const char *kGoConstants = "true false nil iota";
const char *kJavaKeywords =
    "abstract assert break case catch class const continue default do else enum extends final finally "
    "for goto if implements import instanceof interface native new package private protected public "
    "return static strictfp super switch synchronized this throw throws transient try volatile while var "
    "record sealed permits yield";
const char *kJavaTypes = "boolean byte char double float int long short void String Object Integer List Map";
const char *kKotlinKeywords =
    "as break class continue do else for fun if in interface is object package return super this throw "
    "try typealias typeof val var when while by catch constructor data enum finally get import init "
    "internal open override private protected public sealed set suspend companion lateinit inline";
const char *kCsKeywords =
    "abstract as base break case catch checked class const continue default delegate do else enum event "
    "explicit extern finally fixed for foreach goto if implicit in interface internal is lock namespace "
    "new operator out override params private protected public readonly ref return sealed sizeof "
    "stackalloc static struct switch this throw try typeof unchecked unsafe using virtual volatile while "
    "async await var get set record init";
const char *kCsTypes = "bool byte char decimal double float int long object sbyte short string uint ulong ushort void";
const char *kSwiftKeywords =
    "associatedtype class deinit enum extension fileprivate func import init inout internal let open "
    "operator private protocol public rethrows static struct subscript typealias var break case continue "
    "default defer do else fallthrough for guard if in repeat return switch where while as catch is "
    "super self throw throws try async await some any";
const char *kPhpKeywords =
    "abstract and array as break callable case catch class clone const continue declare default do echo "
    "else elseif empty enddeclare endfor endforeach endif endswitch endwhile extends final finally fn for "
    "foreach function global goto if implements include include_once instanceof insteadof interface isset "
    "list match namespace new or print private protected public readonly require require_once return "
    "static switch throw trait try unset use var while yield";
const char *kRubyKeywords =
    "BEGIN END alias and begin break case class def defined? do else elsif end ensure for if in module "
    "next not or redo rescue retry return self super then undef unless until when while yield require "
    "attr_accessor attr_reader attr_writer puts";
const char *kLuaKeywords =
    "and break do else elseif end for function goto if in local not or repeat return then until while";
const char *kLuaConstants = "true false nil self";
const char *kSqlKeywords =
    "select from where and or not insert into values update set delete create table drop alter add "
    "column index view join left right inner outer full on as group by order having limit offset union "
    "all distinct case when then else end primary key foreign references default unique check exists in "
    "between like is asc desc begin commit rollback transaction with returning if";
const char *kSqlTypes =
    "int integer bigint smallint text varchar char boolean bool date time timestamp float real double "
    "numeric decimal serial blob json jsonb uuid";
const char *kQmlKeywords =
    "import property signal readonly required default alias function var let const if else for while "
    "return switch case break continue new typeof in of component pragma on enum";
const char *kQmlTypes = "int real double bool string var list url color point rect size date";
const char *kCssKeywords = "important media import keyframes font-face supports charset from to and not only";
const char *kMakeKeywords = "ifeq ifneq ifdef ifndef else endif include define endef export override";
const char *kDockerKeywords =
    "FROM RUN CMD LABEL EXPOSE ENV ADD COPY ENTRYPOINT VOLUME USER WORKDIR ARG ONBUILD STOPSIGNAL "
    "HEALTHCHECK SHELL AS";

QColor blend(const QColor &a, const QColor &b, double t)
{
    return QColor::fromRgbF(float(a.redF() * (1 - t) + b.redF() * t),
                            float(a.greenF() * (1 - t) + b.greenF() * t),
                            float(a.blueF() * (1 - t) + b.blueF() * t));
}

bool isIdentStart(QChar c) { return c.isLetter() || c == QLatin1Char('_'); }
bool isIdentChar(QChar c) { return c.isLetterOrNumber() || c == QLatin1Char('_'); }

QChar nextNonSpace(const QString &text, int from)
{
    while (from < text.size() && text.at(from).isSpace())
        ++from;
    return from < text.size() ? text.at(from) : QChar();
}

} // namespace

SyntaxHighlighter::SyntaxHighlighter(QObject *parent)
    : QSyntaxHighlighter(parent)
{
    rebuildFormats();
}

void SyntaxHighlighter::setQuickDocument(QQuickTextDocument *document)
{
    if (m_quickDocument == document)
        return;
    m_quickDocument = document;
    attach();
    emit documentChanged();
}

void SyntaxHighlighter::setPlainDocument(QTextDocument *document)
{
    m_plainDocument = document;
    attach();
}

void SyntaxHighlighter::attach()
{
    QTextDocument *source = m_quickDocument ? m_quickDocument->textDocument() : m_plainDocument.data();
    QTextDocument *target = m_active ? source : nullptr;
    if (QSyntaxHighlighter::document() != target)
        setDocument(target);
}

QObject *SyntaxHighlighter::theme() const
{
    return m_theme.data();
}

void SyntaxHighlighter::setTheme(QObject *object)
{
    auto *theme = qobject_cast<Theme *>(object);
    if (m_theme == theme)
        return;
    if (m_theme)
        disconnect(m_theme, nullptr, this, nullptr);
    m_theme = theme;
    if (m_theme)
        connect(m_theme, &Theme::changed, this, [this] {
            rebuildFormats();
            rehighlight();
        });
    rebuildFormats();
    rehighlight();
    emit themeChanged();
}

void SyntaxHighlighter::setActive(bool active)
{
    if (m_active == active)
        return;
    m_active = active;
    attach();
    emit activeChanged();
}

void SyntaxHighlighter::setVivid(bool vivid)
{
    if (m_vivid == vivid)
        return;
    m_vivid = vivid;
    rebuildFormats();
    rehighlight();
    emit vividChanged();
}

void SyntaxHighlighter::setLanguage(const QString &language)
{
    if (m_language == language)
        return;
    m_language = language;

    Rules r;
    const QString &l = language;
    auto cLike = [&r] {
        r.lineComment = QStringLiteral("//");
        r.blockStart = QStringLiteral("/*");
        r.blockEnd = QStringLiteral("*/");
    };

    if (l == QLatin1String("python")) {
        r.keywords = words(kPyKeywords);
        r.constants = words(kPyConstants);
        r.types = words(kPyTypes);
        r.lineComment = QStringLiteral("#");
        r.tripleQuotes = true;
        r.decorators = true;
    } else if (l == QLatin1String("javascript") || l == QLatin1String("typescript")) {
        cLike();
        r.keywords = words(kJsKeywords);
        if (l == QLatin1String("typescript")) {
            r.keywords.unite(words(kTsExtra));
            r.types = words(kTsTypes);
        }
        r.constants = words(kJsConstants);
        r.backtickStrings = true;
        r.decorators = true;
    } else if (l == QLatin1String("json")) {
        r.constants = words("true false null");
        r.keysBeforeColon = true;
        r.capitalizedTypes = false;
        r.lineComment = QStringLiteral("//");
    } else if (l == QLatin1String("c")) {
        cLike();
        r.keywords = words(kCKeywords);
        r.types = words(kCTypes);
        r.constants = words("NULL true false EOF stdin stdout stderr");
        r.lineComment2 = QStringLiteral("#");
    } else if (l == QLatin1String("cpp")) {
        cLike();
        r.keywords = words(kCppKeywords);
        r.types = words(kCppTypes);
        r.constants = words("nullptr NULL true false");
        r.lineComment2 = QStringLiteral("#");
    } else if (l == QLatin1String("csharp")) {
        cLike();
        r.keywords = words(kCsKeywords);
        r.types = words(kCsTypes);
        r.constants = words("true false null");
    } else if (l == QLatin1String("java")) {
        cLike();
        r.keywords = words(kJavaKeywords);
        r.types = words(kJavaTypes);
        r.constants = words("true false null");
        r.decorators = true;
    } else if (l == QLatin1String("kotlin")) {
        cLike();
        r.keywords = words(kKotlinKeywords);
        r.types = words("Int Long Short Byte Float Double Boolean Char String Unit Any Nothing List Map");
        r.constants = words("true false null");
        r.decorators = true;
    } else if (l == QLatin1String("go")) {
        cLike();
        r.keywords = words(kGoKeywords);
        r.types = words(kGoTypes);
        r.constants = words(kGoConstants);
        r.backtickStrings = true;
    } else if (l == QLatin1String("rust")) {
        cLike();
        r.keywords = words(kRustKeywords);
        r.types = words(kRustTypes);
        r.constants = words(kRustConstants);
        r.singleQuoteStrings = false; // lifetimes, 'a
    } else if (l == QLatin1String("swift")) {
        cLike();
        r.keywords = words(kSwiftKeywords);
        r.types = words("Int Double Float Bool String Character Array Dictionary Set Optional Void");
        r.constants = words("true false nil");
        r.decorators = true;
    } else if (l == QLatin1String("php")) {
        cLike();
        r.lineComment2 = QStringLiteral("#");
        r.keywords = words(kPhpKeywords);
        r.constants = words("true false null TRUE FALSE NULL");
        r.dollarVariables = true;
    } else if (l == QLatin1String("ruby")) {
        r.lineComment = QStringLiteral("#");
        r.keywords = words(kRubyKeywords);
        r.constants = words("true false nil");
        r.decorators = true; // @instance variables
    } else if (l == QLatin1String("lua")) {
        r.lineComment = QStringLiteral("--");
        r.blockStart = QStringLiteral("--[[");
        r.blockEnd = QStringLiteral("]]");
        r.keywords = words(kLuaKeywords);
        r.constants = words(kLuaConstants);
        r.types = words("print pairs ipairs require table string math os io type tostring tonumber");
    } else if (l == QLatin1String("sql")) {
        r.lineComment = QStringLiteral("--");
        r.blockStart = QStringLiteral("/*");
        r.blockEnd = QStringLiteral("*/");
        r.keywords = words(kSqlKeywords);
        r.types = words(kSqlTypes);
        r.constants = words("null true false");
        r.caseInsensitive = true;
        r.capitalizedTypes = false;
    } else if (l == QLatin1String("qml")) {
        cLike();
        r.keywords = words(kQmlKeywords);
        r.types = words(kQmlTypes);
        r.constants = words("true false null undefined parent");
        r.keysBeforeColon = true;
        r.backtickStrings = true;
    } else if (l == QLatin1String("css")) {
        r.blockStart = QStringLiteral("/*");
        r.blockEnd = QStringLiteral("*/");
        r.lineComment = QStringLiteral("//"); // SCSS and Less
        r.keywords = words(kCssKeywords);
        r.keysBeforeColon = true;
        r.decorators = true; // @media, @import
        r.capitalizedTypes = false;
    } else if (l == QLatin1String("shell") || l == QLatin1String("makefile") || l == QLatin1String("dockerfile")) {
        r.lineComment = QStringLiteral("#");
        r.keywords = words(kShellKeywords);
        r.types = words(kShellBuiltins);
        r.dollarVariables = true;
        r.capitalizedTypes = false;
        if (l == QLatin1String("makefile"))
            r.keywords.unite(words(kMakeKeywords));
        if (l == QLatin1String("dockerfile"))
            r.keywords.unite(words(kDockerKeywords));
    }
    m_rules = r;
    rehighlight();
    emit languageChanged();
}

void SyntaxHighlighter::rebuildFormats()
{
    const bool light = m_theme && m_theme->isLight();
    const QColor foreground(m_theme ? m_theme->foreground() : QStringLiteral("#d4be98"));
    const QColor background(m_theme ? m_theme->background() : QStringLiteral("#1d2021"));
    const QColor accent(m_theme ? m_theme->accent() : QStringLiteral("#FFD60A"));
    const QColor lighter(m_theme ? m_theme->lighterBackground() : QStringLiteral("#282c2c"));

    // Vivid is a fixed palette with clear contrast between kinds; "theme"
    // uses the terminal colours the Omarchy theme defines.
    struct Palette { const char *key; const char *dark; const char *light; };
    const Palette keyword{"magenta", "#c678dd", "#a626a4"};
    const Palette type{"yellow", "#e5c07b", "#c18401"};
    const Palette constant{"orange", "#d19a66", "#986801"};
    const Palette string{"green", "#98c379", "#50a14f"};
    const Palette function{"blue", "#61afef", "#4078f2"};
    const Palette decorator{"cyan", "#56b6c2", "#0184bc"};
    const Palette property{"red", "#e06c75", "#e45649"};

    auto pick = [&](const Palette &p) {
        const QString fallback = QString::fromLatin1(light ? p.light : p.dark);
        if (m_vivid || !m_theme)
            return QColor(fallback);
        return QColor(m_theme->value(QString::fromLatin1(p.key), fallback));
    };

    for (auto &format : m_formats)
        format = QTextCharFormat();

    auto set = [this](Kind kind, const QColor &color, bool bold = false, bool italic = false) {
        m_formats[kind].setForeground(color);
        if (bold)
            m_formats[kind].setFontWeight(QFont::Bold);
        if (italic)
            m_formats[kind].setFontItalic(true);
    };

    const QColor comment = blend(foreground, background, 0.48);

    set(Keyword, pick(keyword), true);
    set(Type, pick(type));
    set(Constant, pick(constant));
    set(String, pick(string));
    set(Number, pick(constant));
    set(Comment, comment, false, true);
    set(Function, pick(function));
    set(Decorator, pick(decorator));
    set(Property, pick(property));
    set(Tag, pick(property));
    set(Attribute, pick(constant));
    set(Operator, pick(decorator));
    set(Escape, pick(decorator), true);

    set(Heading1, accent, true);
    set(Heading2, pick(type), true);
    set(Heading3, pick(function), true);
    set(Bold, foreground, true);
    set(Italic, foreground, false, true);
    set(Strike, comment);
    m_formats[Strike].setFontStrikeOut(true);
    set(Code, pick(string));
    m_formats[Code].setBackground(lighter);
    set(Link, pick(function));
    m_formats[Link].setFontUnderline(true);
    set(LinkUrl, comment);
    set(Quote, blend(foreground, background, 0.3), false, true);
    set(ListMarker, accent, true);
    set(Rule, comment, true);
    set(Added, pick(string));
    set(Removed, pick(property));
    set(Section, pick(type), true);

}

void SyntaxHighlighter::paint(int start, int length, Kind kind)
{
    if (length > 0)
        setFormat(start, length, m_formats[kind]);
}

void SyntaxHighlighter::highlightBlock(const QString &text)
{
    setCurrentBlockState(0);
    const QString &l = m_language;
    if (l == QLatin1String("markdown"))
        highlightMarkdown(text);
    else if (l == QLatin1String("html"))
        highlightMarkup(text);
    else if (l == QLatin1String("yaml"))
        highlightYaml(text);
    else if (l == QLatin1String("toml"))
        highlightIni(text);
    else if (l == QLatin1String("diff"))
        highlightDiff(text);
    else if (!l.isEmpty() && l != QLatin1String("plain"))
        highlightCode(text);
}

// States carried from one line to the next for code.
enum CodeState { Normal = 0, InBlockComment = 1, InTripleDouble = 2, InTripleSingle = 3, InBacktick = 4 };

void SyntaxHighlighter::highlightCode(const QString &text)
{
    const Rules &r = m_rules;
    const int n = int(text.size());
    const QStringView view(text);
    int i = 0;

    // Finishes a construct opened on an earlier line.
    auto closeFrom = [&](int from, int searchFrom, const QString &end, Kind kind, int state, bool escapes) -> int {
        int at = searchFrom;
        while (true) {
            at = int(text.indexOf(end, at));
            if (at < 0) {
                paint(from, n - from, kind);
                setCurrentBlockState(state);
                return n;
            }
            if (escapes && at > 0 && text.at(at - 1) == QLatin1Char('\\')) {
                ++at;
                continue;
            }
            paint(from, at + int(end.size()) - from, kind);
            return at + int(end.size());
        }
    };

    switch (previousBlockState()) {
    case InBlockComment:
        i = closeFrom(0, 0, r.blockEnd, Comment, InBlockComment, false);
        break;
    case InTripleDouble:
        i = closeFrom(0, 0, QStringLiteral("\"\"\""), String, InTripleDouble, false);
        break;
    case InTripleSingle:
        i = closeFrom(0, 0, QStringLiteral("'''"), String, InTripleSingle, false);
        break;
    case InBacktick:
        i = closeFrom(0, 0, QStringLiteral("`"), String, InBacktick, true);
        break;
    default:
        break;
    }

    while (i < n) {
        const QChar c = text.at(i);

        if (!r.blockStart.isEmpty() && view.mid(i).startsWith(r.blockStart)) {
            // The search starts after the opening marker, so "/*/" stays open.
            i = closeFrom(i, i + int(r.blockStart.size()), r.blockEnd, Comment, InBlockComment, false);
            continue;
        }
        if ((!r.lineComment.isEmpty() && view.mid(i).startsWith(r.lineComment))
            || (!r.lineComment2.isEmpty() && view.mid(i).startsWith(r.lineComment2))) {
            paint(i, n - i, Comment);
            return;
        }
        if (r.tripleQuotes && (view.mid(i).startsWith(u"\"\"\"") || view.mid(i).startsWith(u"'''"))) {
            const bool dq = c == QLatin1Char('"');
            const int start = i;
            const int at = int(text.indexOf(dq ? QStringLiteral("\"\"\"") : QStringLiteral("'''"), i + 3));
            if (at < 0) {
                paint(start, n - start, String);
                setCurrentBlockState(dq ? InTripleDouble : InTripleSingle);
                return;
            }
            paint(start, at + 3 - start, String);
            i = at + 3;
            continue;
        }
        if (c == QLatin1Char('"') || (c == QLatin1Char('\'') && r.singleQuoteStrings)
            || (c == QLatin1Char('`') && r.backtickStrings)) {
            const int start = i;
            int j = i + 1;
            bool closed = false;
            while (j < n) {
                const QChar d = text.at(j);
                if (d == QLatin1Char('\\') && j + 1 < n) {
                    j += 2;
                    continue;
                }
                if (d == c) {
                    closed = true;
                    ++j;
                    break;
                }
                ++j;
            }
            Kind kind = String;
            if (closed && r.keysBeforeColon && nextNonSpace(text, j) == QLatin1Char(':'))
                kind = Property;
            paint(start, j - start, kind);
            // Escapes stand out inside the string.
            if (kind == String) {
                for (int k = start + 1; k < j - 1; ++k) {
                    if (text.at(k) == QLatin1Char('\\')) {
                        paint(k, 2, Escape);
                        ++k;
                    }
                }
            }
            if (!closed && c == QLatin1Char('`')) {
                setCurrentBlockState(InBacktick);
                return;
            }
            i = j;
            continue;
        }
        if (c.isDigit() || (c == QLatin1Char('.') && i + 1 < n && text.at(i + 1).isDigit())) {
            const int start = i;
            ++i;
            while (i < n) {
                const QChar d = text.at(i);
                if (d.isLetterOrNumber() || d == QLatin1Char('.') || d == QLatin1Char('_')) {
                    ++i;
                } else if ((d == QLatin1Char('+') || d == QLatin1Char('-'))
                           && (text.at(i - 1) == QLatin1Char('e') || text.at(i - 1) == QLatin1Char('E'))
                           && !text.mid(start, 2).startsWith(QLatin1String("0x"), Qt::CaseInsensitive)) {
                    ++i;
                } else {
                    break;
                }
            }
            paint(start, i - start, Number);
            continue;
        }
        if (r.dollarVariables && c == QLatin1Char('$') && i + 1 < n) {
            const int start = i;
            int j = i + 1;
            if (text.at(j) == QLatin1Char('{') || text.at(j) == QLatin1Char('(')) {
                const QChar close = text.at(j) == QLatin1Char('{') ? QLatin1Char('}') : QLatin1Char(')');
                const int at = int(text.indexOf(close, j));
                j = at < 0 ? n : at + 1;
            } else if (isIdentStart(text.at(j))) {
                while (j < n && isIdentChar(text.at(j)))
                    ++j;
            } else {
                ++j; // $1, $@, $?, $$
            }
            paint(start, j - start, Property);
            i = j;
            continue;
        }
        if (r.decorators && c == QLatin1Char('@') && i + 1 < n && (isIdentStart(text.at(i + 1)) || text.at(i + 1) == QLatin1Char('@'))) {
            const int start = i;
            ++i;
            while (i < n && (isIdentChar(text.at(i)) || text.at(i) == QLatin1Char('.') || text.at(i) == QLatin1Char('@') || text.at(i) == QLatin1Char('-')))
                ++i;
            paint(start, i - start, Decorator);
            continue;
        }
        if (isIdentStart(c)) {
            const int start = i;
            while (i < n && (isIdentChar(text.at(i))
                             || (m_language == QLatin1String("css") && text.at(i) == QLatin1Char('-'))))
                ++i;
            // Ruby's defined? and the like.
            const QString word = text.mid(start, i - start);
            const QString key = r.caseInsensitive ? word.toLower() : word;
            const QChar after = nextNonSpace(text, i);
            const bool beforeColon = after == QLatin1Char(':')
                && !(i + 1 < n && text.at(i) == QLatin1Char(':') && text.at(i + 1) == QLatin1Char(':'));

            if (r.keywords.contains(key))
                paint(start, i - start, Keyword);
            else if (r.constants.contains(key))
                paint(start, i - start, Constant);
            else if (r.types.contains(key))
                paint(start, i - start, Type);
            else if (after == QLatin1Char('('))
                paint(start, i - start, Function);
            else if (r.keysBeforeColon && beforeColon)
                paint(start, i - start, Property);
            else if (r.capitalizedTypes && word.at(0).isUpper() && word.size() > 1
                     && std::any_of(word.begin(), word.end(), [](QChar ch) { return ch.isLower(); }))
                paint(start, i - start, Type);
            continue;
        }
        if (QStringView(u"+-*/%=<>!&|^~?:").contains(c)) {
            paint(i, 1, Operator);
            ++i;
            continue;
        }
        ++i;
    }
}

// Markdown keeps whether a fenced code block is open across lines.
enum MarkdownState { InFenceBacktick = 10, InFenceTilde = 11 };

void SyntaxHighlighter::highlightMarkdown(const QString &text)
{
    static const QRegularExpression fence(QStringLiteral("^\\s{0,3}(```|~~~)"));
    static const QRegularExpression heading(QStringLiteral("^\\s{0,3}(#{1,6})(\\s|$)"));
    static const QRegularExpression rule(QStringLiteral("^\\s{0,3}([-*_])(\\s*\\1){2,}\\s*$"));
    static const QRegularExpression quote(QStringLiteral("^\\s*(>+\\s?)+"));
    static const QRegularExpression list(QStringLiteral("^\\s*([-*+]|\\d+[.)])\\s+(\\[[ xX]\\]\\s)?"));
    static const QRegularExpression setext(QStringLiteral("^\\s{0,3}(=+|-+)\\s*$"));

    const int n = int(text.size());
    const int previous = previousBlockState();
    if (previous == InFenceBacktick || previous == InFenceTilde) {
        const auto match = fence.match(text);
        const bool closes = match.hasMatch()
            && match.captured(1).at(0) == (previous == InFenceBacktick ? QLatin1Char('`') : QLatin1Char('~'));
        paint(0, n, Code);
        if (!closes)
            setCurrentBlockState(previous);
        return;
    }

    if (const auto match = fence.match(text); match.hasMatch()) {
        paint(0, n, Code);
        setCurrentBlockState(match.captured(1).at(0) == QLatin1Char('`') ? InFenceBacktick : InFenceTilde);
        return;
    }
    if (const auto match = heading.match(text); match.hasMatch()) {
        const int level = int(match.capturedLength(1));
        paint(0, n, level == 1 ? Heading1 : level == 2 ? Heading2 : Heading3);
        return;
    }
    if (rule.match(text).hasMatch() || setext.match(text).hasMatch()) {
        paint(0, n, Rule);
        return;
    }

    int contentStart = 0;
    if (const auto match = quote.match(text); match.hasMatch()) {
        paint(0, n, Quote);
        paint(0, int(match.capturedEnd()), ListMarker);
        contentStart = int(match.capturedEnd());
    }
    if (const auto match = list.match(text, contentStart); match.hasMatch() && match.capturedStart() == contentStart) {
        paint(int(match.capturedStart(1)), int(match.capturedLength(1)), ListMarker);
        if (match.capturedLength(2) > 0)
            paint(int(match.capturedStart(2)), int(match.capturedLength(2)), Keyword);
        contentStart = int(match.capturedEnd());
    }
    highlightMarkdownInline(text, contentStart, n);
}

void SyntaxHighlighter::highlightMarkdownInline(const QString &text, int from, int to)
{
    // Everything that is code is claimed first, so "*" inside `a * b` is not
    // taken for emphasis.
    QVector<bool> taken(text.size(), false);
    auto claim = [&](int start, int length) {
        for (int k = start; k < start + length && k < taken.size(); ++k)
            taken[k] = true;
    };
    auto free = [&](int start, int length) {
        for (int k = start; k < start + length && k < taken.size(); ++k)
            if (taken[k])
                return false;
        return true;
    };

    static const QRegularExpression code(QStringLiteral("(`+)(.+?)\\1"));
    static const QRegularExpression link(QStringLiteral("!?\\[([^\\]]*)\\]\\(([^)\\s]*)(\\s+\"[^\"]*\")?\\)"));
    static const QRegularExpression refLink(QStringLiteral("^\\s*\\[[^\\]]+\\]:\\s+\\S+"));
    static const QRegularExpression autoLink(QStringLiteral("<(https?://[^>]+)>|\\bhttps?://[^\\s)>\\]]+"));
    static const QRegularExpression bold(QStringLiteral("(\\*\\*|__)(?=\\S)(.+?)(?<=\\S)\\1"));
    static const QRegularExpression italic(QStringLiteral("(?<![*_\\w])([*_])(?=\\S)(.+?)(?<=\\S)\\1(?![*_\\w])"));
    static const QRegularExpression strike(QStringLiteral("~~(?=\\S)(.+?)(?<=\\S)~~"));
    static const QRegularExpression pipe(QStringLiteral("\\|"));

    const QString slice = text.left(to);

    for (auto it = code.globalMatch(slice, from); it.hasNext();) {
        const auto m = it.next();
        paint(int(m.capturedStart()), int(m.capturedLength()), Code);
        claim(int(m.capturedStart()), int(m.capturedLength()));
    }
    if (const auto m = refLink.match(slice); m.hasMatch() && m.capturedStart() >= from) {
        paint(int(m.capturedStart()), int(m.capturedLength()), LinkUrl);
        return;
    }
    for (auto it = link.globalMatch(slice, from); it.hasNext();) {
        const auto m = it.next();
        if (!free(int(m.capturedStart()), int(m.capturedLength())))
            continue;
        paint(int(m.capturedStart()), int(m.capturedLength()), LinkUrl);
        paint(int(m.capturedStart(1)), int(m.capturedLength(1)), Link);
        claim(int(m.capturedStart()), int(m.capturedLength()));
    }
    for (auto it = autoLink.globalMatch(slice, from); it.hasNext();) {
        const auto m = it.next();
        if (!free(int(m.capturedStart()), int(m.capturedLength())))
            continue;
        paint(int(m.capturedStart()), int(m.capturedLength()), Link);
        claim(int(m.capturedStart()), int(m.capturedLength()));
    }

    auto emphasis = [&](const QRegularExpression &expression, Kind kind) {
        for (auto it = expression.globalMatch(slice, from); it.hasNext();) {
            const auto m = it.next();
            const int start = int(m.capturedStart());
            const int length = int(m.capturedLength());
            if (!free(start, length))
                continue;
            // Merge with what is already there, so bold-italic is both.
            for (int k = start; k < start + length; ++k) {
                QTextCharFormat f = format(k);
                if (kind == Bold)
                    f.setFontWeight(QFont::Bold);
                else if (kind == Italic)
                    f.setFontItalic(true);
                else if (kind == Strike) {
                    f.setFontStrikeOut(true);
                    f.setForeground(m_formats[Strike].foreground());
                }
                setFormat(k, 1, f);
            }
        }
    };
    emphasis(bold, Bold);
    emphasis(italic, Italic);
    emphasis(strike, Strike);

    if (slice.trimmed().startsWith(QLatin1Char('|'))) {
        for (auto it = pipe.globalMatch(slice, from); it.hasNext();) {
            const auto m = it.next();
            if (free(int(m.capturedStart()), 1))
                paint(int(m.capturedStart()), 1, ListMarker);
        }
    }
}

enum MarkupState { InMarkupComment = 20, InMarkupTag = 21 };

void SyntaxHighlighter::highlightMarkup(const QString &text)
{
    const int n = int(text.size());
    int i = 0;
    bool inTag = previousBlockState() == InMarkupTag;

    if (previousBlockState() == InMarkupComment) {
        const int at = int(text.indexOf(QStringLiteral("-->")));
        if (at < 0) {
            paint(0, n, Comment);
            setCurrentBlockState(InMarkupComment);
            return;
        }
        paint(0, at + 3, Comment);
        i = at + 3;
    }

    while (i < n) {
        const QChar c = text.at(i);
        if (!inTag) {
            if (QStringView(text).mid(i).startsWith(u"<!--")) {
                const int at = int(text.indexOf(QStringLiteral("-->"), i + 4));
                if (at < 0) {
                    paint(i, n - i, Comment);
                    setCurrentBlockState(InMarkupComment);
                    return;
                }
                paint(i, at + 3 - i, Comment);
                i = at + 3;
                continue;
            }
            if (c == QLatin1Char('<') && i + 1 < n
                && (text.at(i + 1).isLetter() || QStringView(u"/!?").contains(text.at(i + 1)))) {
                const int start = i;
                ++i;
                while (i < n && (text.at(i).isLetterOrNumber() || QStringView(u"/!?:-_.").contains(text.at(i))))
                    ++i;
                paint(start, i - start, Tag);
                inTag = true;
                continue;
            }
            if (c == QLatin1Char('&')) {
                const int at = int(text.indexOf(QLatin1Char(';'), i));
                if (at > i && at - i < 12) {
                    paint(i, at + 1 - i, Escape);
                    i = at + 1;
                    continue;
                }
            }
            ++i;
            continue;
        }

        // Inside a tag: attributes, values, and the closing bracket.
        if (c == QLatin1Char('>') || (c == QLatin1Char('/') && i + 1 < n && text.at(i + 1) == QLatin1Char('>'))
            || (c == QLatin1Char('?') && i + 1 < n && text.at(i + 1) == QLatin1Char('>'))) {
            const int length = c == QLatin1Char('>') ? 1 : 2;
            paint(i, length, Tag);
            i += length;
            inTag = false;
            continue;
        }
        if (c == QLatin1Char('"') || c == QLatin1Char('\'')) {
            const int at = int(text.indexOf(c, i + 1));
            const int end = at < 0 ? n : at + 1;
            paint(i, end - i, String);
            i = end;
            continue;
        }
        if (c.isLetter() || c == QLatin1Char('_') || c == QLatin1Char(':') || c == QLatin1Char('@')) {
            const int start = i;
            while (i < n && (text.at(i).isLetterOrNumber() || QStringView(u"-_:.@").contains(text.at(i))))
                ++i;
            paint(start, i - start, Attribute);
            continue;
        }
        ++i;
    }
    if (inTag)
        setCurrentBlockState(InMarkupTag);
}

void SyntaxHighlighter::highlightYaml(const QString &text)
{
    static const QRegularExpression key(QStringLiteral("^(\\s*)(- )?([^\\s#:'\"][^#:]*?|\"[^\"]*\"|'[^']*')\\s*:(\\s|$)"));
    static const QRegularExpression dash(QStringLiteral("^\\s*(-)(\\s|$)"));
    static const QRegularExpression document(QStringLiteral("^(---|\\.\\.\\.)\\s*$"));
    static const QRegularExpression scalar(QStringLiteral(
        "(\"(?:[^\"\\\\]|\\\\.)*\"|'[^']*')|(?<![\\w.])(-?\\d[\\d_.eE+-]*)(?![\\w.])"
        "|\\b(true|false|yes|no|on|off|null|True|False|Null|NULL|~)\\b|([&*][\\w-]+)|(!![\\w]+)"));
    static const QRegularExpression comment(QStringLiteral("(^|\\s)#.*$"));

    const int n = int(text.size());
    if (document.match(text).hasMatch()) {
        paint(0, n, Rule);
        return;
    }
    int valueStart = 0;
    if (const auto m = key.match(text); m.hasMatch()) {
        if (m.capturedLength(2) > 0)
            paint(int(m.capturedStart(2)), 1, ListMarker);
        paint(int(m.capturedStart(3)), int(m.capturedLength(3)), Property);
        valueStart = int(m.capturedEnd(3)) + 1;
    } else if (const auto d = dash.match(text); d.hasMatch()) {
        paint(int(d.capturedStart(1)), 1, ListMarker);
        valueStart = int(d.capturedEnd(1));
    }
    for (auto it = scalar.globalMatch(text, valueStart); it.hasNext();) {
        const auto m = it.next();
        if (m.capturedLength(1))
            paint(int(m.capturedStart(1)), int(m.capturedLength(1)), String);
        else if (m.capturedLength(2))
            paint(int(m.capturedStart(2)), int(m.capturedLength(2)), Number);
        else if (m.capturedLength(3))
            paint(int(m.capturedStart(3)), int(m.capturedLength(3)), Constant);
        else if (m.capturedLength(4))
            paint(int(m.capturedStart(4)), int(m.capturedLength(4)), Decorator);
        else if (m.capturedLength(5))
            paint(int(m.capturedStart(5)), int(m.capturedLength(5)), Type);
    }
    // A # inside a quoted string is not a comment.
    for (auto it = comment.globalMatch(text); it.hasNext();) {
        const auto m = it.next();
        const int start = int(m.capturedStart()) + int(m.capturedLength(1));
        if (format(start).foreground() == m_formats[String].foreground() && start > 0)
            continue;
        paint(start, n - start, Comment);
        break;
    }
}

void SyntaxHighlighter::highlightIni(const QString &text)
{
    static const QRegularExpression section(QStringLiteral("^\\s*\\[\\[?[^\\]]*\\]\\]?\\s*$"));
    static const QRegularExpression comment(QStringLiteral("^\\s*[#;]"));
    static const QRegularExpression key(QStringLiteral("^\\s*([\\w.\\-\"' ]+?)\\s*[=:]"));
    static const QRegularExpression value(QStringLiteral(
        "(\"(?:[^\"\\\\]|\\\\.)*\"|'[^']*')|(?<![\\w.])(-?\\d[\\d_.eE:+-]*)(?![\\w])|\\b(true|false|yes|no|on|off)\\b|(\\s#.*$)"));

    const int n = int(text.size());
    if (comment.match(text).hasMatch()) {
        paint(0, n, Comment);
        return;
    }
    if (section.match(text).hasMatch()) {
        paint(0, n, Section);
        return;
    }
    int from = 0;
    if (const auto m = key.match(text); m.hasMatch()) {
        paint(int(m.capturedStart(1)), int(m.capturedLength(1)), Property);
        from = int(m.capturedEnd());
        paint(from - 1, 1, Operator);
    }
    for (auto it = value.globalMatch(text, from); it.hasNext();) {
        const auto m = it.next();
        if (m.capturedLength(1))
            paint(int(m.capturedStart(1)), int(m.capturedLength(1)), String);
        else if (m.capturedLength(2))
            paint(int(m.capturedStart(2)), int(m.capturedLength(2)), Number);
        else if (m.capturedLength(3))
            paint(int(m.capturedStart(3)), int(m.capturedLength(3)), Constant);
        else if (m.capturedLength(4))
            paint(int(m.capturedStart(4)), n - int(m.capturedStart(4)), Comment);
    }
}

void SyntaxHighlighter::highlightDiff(const QString &text)
{
    const int n = int(text.size());
    if (text.startsWith(QLatin1String("+++")) || text.startsWith(QLatin1String("---"))
        || text.startsWith(QLatin1String("diff ")) || text.startsWith(QLatin1String("index ")))
        paint(0, n, Bold);
    else if (text.startsWith(QLatin1String("@@")))
        paint(0, n, Decorator);
    else if (text.startsWith(QLatin1Char('+')))
        paint(0, n, Added);
    else if (text.startsWith(QLatin1Char('-')))
        paint(0, n, Removed);
}

QString SyntaxHighlighter::languageFor(const QString &fileName, const QString &firstLine)
{
    const QFileInfo info(fileName);
    const QString name = info.fileName().toLower();
    const QString suffix = info.suffix().toLower();

    static const QHash<QString, QString> byName = {
        {"makefile", "makefile"}, {"gnumakefile", "makefile"}, {"dockerfile", "dockerfile"},
        {"containerfile", "dockerfile"}, {"pkgbuild", "shell"}, {".bashrc", "shell"},
        {".zshrc", "shell"}, {".profile", "shell"}, {".bash_profile", "shell"}, {".env", "shell"},
        {"cmakelists.txt", "shell"}, {".gitconfig", "toml"}, {".editorconfig", "toml"},
        {"cargo.lock", "toml"}, {"readme", "markdown"},
    };
    static const QHash<QString, QString> bySuffix = {
        {"md", "markdown"}, {"markdown", "markdown"}, {"mdown", "markdown"}, {"mkd", "markdown"},
        {"py", "python"}, {"pyw", "python"}, {"pyi", "python"},
        {"js", "javascript"}, {"mjs", "javascript"}, {"cjs", "javascript"}, {"jsx", "javascript"},
        {"ts", "typescript"}, {"tsx", "typescript"}, {"mts", "typescript"},
        {"json", "json"}, {"jsonc", "json"}, {"json5", "json"}, {"geojson", "json"}, {"ipynb", "json"},
        {"html", "html"}, {"htm", "html"}, {"xhtml", "html"}, {"xml", "html"}, {"svg", "html"},
        {"vue", "html"}, {"plist", "html"}, {"ui", "html"}, {"qrc", "html"},
        {"css", "css"}, {"scss", "css"}, {"sass", "css"}, {"less", "css"},
        {"sh", "shell"}, {"bash", "shell"}, {"zsh", "shell"}, {"fish", "shell"}, {"ksh", "shell"},
        {"c", "c"}, {"h", "cpp"}, {"cpp", "cpp"}, {"cc", "cpp"}, {"cxx", "cpp"}, {"hpp", "cpp"},
        {"hh", "cpp"}, {"hxx", "cpp"}, {"ino", "cpp"},
        {"cs", "csharp"}, {"java", "java"}, {"kt", "kotlin"}, {"kts", "kotlin"},
        {"go", "go"}, {"rs", "rust"}, {"swift", "swift"}, {"php", "php"},
        {"rb", "ruby"}, {"rake", "ruby"}, {"gemspec", "ruby"}, {"lua", "lua"},
        {"sql", "sql"}, {"qml", "qml"},
        {"yaml", "yaml"}, {"yml", "yaml"},
        {"toml", "toml"}, {"ini", "toml"}, {"cfg", "toml"}, {"conf", "toml"}, {"desktop", "toml"},
        {"service", "toml"}, {"properties", "toml"},
        {"diff", "diff"}, {"patch", "diff"}, {"mk", "makefile"}, {"pro", "makefile"}, {"pri", "makefile"},
    };

    if (byName.contains(name))
        return byName.value(name);
    if (name.startsWith(QLatin1String("dockerfile")))
        return QStringLiteral("dockerfile");
    if (bySuffix.contains(suffix))
        return bySuffix.value(suffix);

    if (firstLine.startsWith(QLatin1String("#!"))) {
        if (firstLine.contains(QLatin1String("python")))
            return QStringLiteral("python");
        if (firstLine.contains(QLatin1String("node")) || firstLine.contains(QLatin1String("deno")))
            return QStringLiteral("javascript");
        if (firstLine.contains(QLatin1String("ruby")))
            return QStringLiteral("ruby");
        if (firstLine.contains(QLatin1String("lua")))
            return QStringLiteral("lua");
        if (firstLine.contains(QLatin1String("php")))
            return QStringLiteral("php");
        return QStringLiteral("shell");
    }
    if (firstLine.startsWith(QLatin1String("<?xml")) || firstLine.startsWith(QLatin1String("<!DOCTYPE"), Qt::CaseInsensitive))
        return QStringLiteral("html");
    if (firstLine.startsWith(QLatin1String("diff --git")))
        return QStringLiteral("diff");
    return QStringLiteral("plain");
}

QString SyntaxHighlighter::displayName(const QString &language)
{
    for (const auto &info : kLanguages)
        if (language == QLatin1String(info.id))
            return QString::fromLatin1(info.name);
    return QStringLiteral("Plain text");
}

QVariantList SyntaxHighlighter::languageList()
{
    QVariantList list;
    for (const auto &info : kLanguages)
        list.append(QVariantMap{{"id", QString::fromLatin1(info.id)}, {"name", QString::fromLatin1(info.name)}});
    return list;
}

QString SyntaxHighlighter::lineComment(const QString &language)
{
    static const QHash<QString, QString> comments = {
        {"python", "# "}, {"shell", "# "}, {"makefile", "# "}, {"dockerfile", "# "}, {"yaml", "# "},
        {"toml", "# "}, {"ruby", "# "}, {"javascript", "// "}, {"typescript", "// "}, {"c", "// "},
        {"cpp", "// "}, {"csharp", "// "}, {"java", "// "}, {"kotlin", "// "}, {"go", "// "},
        {"rust", "// "}, {"swift", "// "}, {"php", "// "}, {"qml", "// "}, {"json", "// "},
        {"css", "// "}, {"lua", "-- "}, {"sql", "-- "},
    };
    return comments.value(language);
}

QString SyntaxHighlighter::colorOf(const QString &kind) const
{
    static const QHash<QString, int> kinds = {
        {"keyword", Keyword}, {"type", Type}, {"constant", Constant}, {"string", String},
        {"number", Number}, {"comment", Comment}, {"function", Function}, {"decorator", Decorator},
        {"property", Property}, {"heading", Heading1}, {"heading2", Heading2}, {"heading3", Heading3},
        {"code", Code}, {"link", Link}, {"quote", Quote}, {"marker", ListMarker},
    };
    const auto it = kinds.constFind(kind);
    if (it == kinds.constEnd())
        return {};
    return m_formats[*it].foreground().color().name();
}
