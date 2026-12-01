//! Syntax highlighter: a port of the Qt app's `SyntaxHighlighter`.
//!
//! One line at a time, with a small state number carried to the next line (block comments, triple
//! quotes, backticks, Markdown fences, HTML comments and open tags). Code languages share one
//! tokenizer; Markdown, HTML/XML, YAML, TOML/INI and diffs have their own line rules. The
//! regular expressions of the C++ are hand-written here (the `regex` crate has no look-around or
//! back-references, and nothing may allocate per token).
#![allow(dead_code)]

use eframe::egui;
use std::cell::RefCell;
use std::collections::HashSet;
use std::ops::Range;

use crate::theme::{Theme, blend};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Keyword,
    Type,
    Constant,
    String,
    Number,
    Comment,
    Function,
    Decorator,
    Property,
    Tag,
    Attribute,
    Operator,
    Escape,
    Heading1,
    Heading2,
    Heading3,
    Bold,
    Italic,
    Strike,
    Code,
    Link,
    LinkUrl,
    Quote,
    ListMarker,
    Rule,
    Added,
    Removed,
    Section,
}

const ALL_KINDS: [Kind; 28] = [
    Kind::Keyword,
    Kind::Type,
    Kind::Constant,
    Kind::String,
    Kind::Number,
    Kind::Comment,
    Kind::Function,
    Kind::Decorator,
    Kind::Property,
    Kind::Tag,
    Kind::Attribute,
    Kind::Operator,
    Kind::Escape,
    Kind::Heading1,
    Kind::Heading2,
    Kind::Heading3,
    Kind::Bold,
    Kind::Italic,
    Kind::Strike,
    Kind::Code,
    Kind::Link,
    Kind::LinkUrl,
    Kind::Quote,
    Kind::ListMarker,
    Kind::Rule,
    Kind::Added,
    Kind::Removed,
    Kind::Section,
];

/// State carried from the end of one line to the start of the next (0 = normal).
/// Mirrors QSyntaxHighlighter block state.
pub type LineState = i32;

// Code states.
const IN_BLOCK_COMMENT: LineState = 1;
const IN_TRIPLE_DOUBLE: LineState = 2;
const IN_TRIPLE_SINGLE: LineState = 3;
const IN_BACKTICK: LineState = 4;
// Markdown.
const IN_FENCE_BACKTICK: LineState = 10;
const IN_FENCE_TILDE: LineState = 11;
// Markup.
const IN_MARKUP_COMMENT: LineState = 20;
const IN_MARKUP_TAG: LineState = 21;

// ---------------------------------------------------------------------------------------------
// Languages
// ---------------------------------------------------------------------------------------------

const LANGUAGES: &[(&str, &str)] = &[
    ("plain", "Plain text"),
    ("markdown", "Markdown"),
    ("python", "Python"),
    ("javascript", "JavaScript"),
    ("typescript", "TypeScript"),
    ("json", "JSON"),
    ("html", "HTML / XML"),
    ("css", "CSS"),
    ("shell", "Shell"),
    ("c", "C"),
    ("cpp", "C++"),
    ("csharp", "C#"),
    ("java", "Java"),
    ("kotlin", "Kotlin"),
    ("go", "Go"),
    ("rust", "Rust"),
    ("swift", "Swift"),
    ("php", "PHP"),
    ("ruby", "Ruby"),
    ("lua", "Lua"),
    ("sql", "SQL"),
    ("qml", "QML"),
    ("yaml", "YAML"),
    ("toml", "TOML / INI"),
    ("makefile", "Makefile"),
    ("dockerfile", "Dockerfile"),
    ("diff", "Diff"),
];

const C_KEYWORDS: &str = "auto break case const continue default do else enum extern for goto if inline register restrict \
    return sizeof static struct switch typedef union volatile while _Alignas _Atomic _Bool _Generic \
    _Noreturn _Static_assert _Thread_local";
const C_TYPES: &str = "void char short int long float double signed unsigned bool size_t ssize_t int8_t int16_t int32_t \
    int64_t uint8_t uint16_t uint32_t uint64_t intptr_t uintptr_t FILE wchar_t";
const CPP_KEYWORDS: &str = "alignas alignof and asm break case catch class co_await co_return co_yield concept const consteval \
    constexpr constinit const_cast continue decltype default delete do dynamic_cast else enum explicit \
    export extern final for friend goto if inline mutable namespace new noexcept not operator or \
    override private protected public reinterpret_cast requires return sizeof static static_assert \
    static_cast struct switch template this thread_local throw try typedef typeid typename union using \
    virtual volatile while signals slots emit Q_OBJECT Q_PROPERTY Q_INVOKABLE";
const CPP_TYPES: &str = "void char char8_t char16_t char32_t short int long float double signed unsigned bool auto size_t \
    int8_t int16_t int32_t int64_t uint8_t uint16_t uint32_t uint64_t wchar_t qint64 qreal";
const JS_KEYWORDS: &str = "async await break case catch class const continue debugger default delete do else export extends \
    finally for from function get if import in instanceof let new of return set static super switch \
    this throw try typeof var void while with yield as";
const TS_EXTRA: &str = "abstract declare enum implements interface keyof namespace private protected public readonly type \
    satisfies is infer module";
const TS_TYPES: &str = "any boolean never number object string symbol unknown bigint void";
const JS_CONSTANTS: &str = "true false null undefined NaN Infinity";
const PY_KEYWORDS: &str = "and as assert async await break class continue def del elif else except finally for from global \
    if import in is lambda nonlocal not or pass raise return try while with yield match case";
const PY_CONSTANTS: &str = "True False None self cls __name__ __main__ __init__ __file__";
const PY_TYPES: &str = "int float str bool list dict set tuple bytes bytearray object type range complex frozenset \
    Exception ValueError TypeError KeyError IndexError RuntimeError print len open isinstance super \
    enumerate zip map filter sorted reversed min max sum abs any all input";
const SHELL_KEYWORDS: &str = "if then else elif fi case esac for while until do done in function select time return exit break \
    continue local export readonly declare unset shift source alias set trap eval exec";
const SHELL_BUILTINS: &str = "echo printf cd pwd test read cat grep sed awk cut sort uniq tr head tail ls cp mv rm mkdir touch \
    chmod chown find xargs curl wget git sudo pacman systemctl true false";
const RUST_KEYWORDS: &str = "as async await break const continue crate dyn else enum extern fn for if impl in let loop match mod \
    move mut pub ref return self Self static struct super trait type unsafe use where while macro_rules";
const RUST_TYPES: &str = "i8 i16 i32 i64 i128 isize u8 u16 u32 u64 u128 usize f32 f64 bool char str String Vec Option Result \
    Box Rc Arc HashMap HashSet";
const RUST_CONSTANTS: &str = "true false None Some Ok Err";
const GO_KEYWORDS: &str = "break case chan const continue default defer else fallthrough for func go goto if import interface \
    map package range return select struct switch type var";
const GO_TYPES: &str = "bool byte complex64 complex128 error float32 float64 int int8 int16 int32 int64 rune string uint \
    uint8 uint16 uint32 uint64 uintptr any";
const GO_CONSTANTS: &str = "true false nil iota";
const JAVA_KEYWORDS: &str = "abstract assert break case catch class const continue default do else enum extends final finally \
    for goto if implements import instanceof interface native new package private protected public \
    return static strictfp super switch synchronized this throw throws transient try volatile while var \
    record sealed permits yield";
const JAVA_TYPES: &str = "boolean byte char double float int long short void String Object Integer List Map";
const KOTLIN_KEYWORDS: &str = "as break class continue do else for fun if in interface is object package return super this throw \
    try typealias typeof val var when while by catch constructor data enum finally get import init \
    internal open override private protected public sealed set suspend companion lateinit inline";
const CS_KEYWORDS: &str = "abstract as base break case catch checked class const continue default delegate do else enum event \
    explicit extern finally fixed for foreach goto if implicit in interface internal is lock namespace \
    new operator out override params private protected public readonly ref return sealed sizeof \
    stackalloc static struct switch this throw try typeof unchecked unsafe using virtual volatile while \
    async await var get set record init";
const CS_TYPES: &str = "bool byte char decimal double float int long object sbyte short string uint ulong ushort void";
const SWIFT_KEYWORDS: &str = "associatedtype class deinit enum extension fileprivate func import init inout internal let open \
    operator private protocol public rethrows static struct subscript typealias var break case continue \
    default defer do else fallthrough for guard if in repeat return switch where while as catch is \
    super self throw throws try async await some any";
const PHP_KEYWORDS: &str = "abstract and array as break callable case catch class clone const continue declare default do echo \
    else elseif empty enddeclare endfor endforeach endif endswitch endwhile extends final finally fn for \
    foreach function global goto if implements include include_once instanceof insteadof interface isset \
    list match namespace new or print private protected public readonly require require_once return \
    static switch throw trait try unset use var while yield";
const RUBY_KEYWORDS: &str = "BEGIN END alias and begin break case class def defined? do else elsif end ensure for if in module \
    next not or redo rescue retry return self super then undef unless until when while yield require \
    attr_accessor attr_reader attr_writer puts";
const LUA_KEYWORDS: &str = "and break do else elseif end for function goto if in local not or repeat return then until while";
const LUA_CONSTANTS: &str = "true false nil self";
const SQL_KEYWORDS: &str = "select from where and or not insert into values update set delete create table drop alter add \
    column index view join left right inner outer full on as group by order having limit offset union \
    all distinct case when then else end primary key foreign references default unique check exists in \
    between like is asc desc begin commit rollback transaction with returning if";
const SQL_TYPES: &str = "int integer bigint smallint text varchar char boolean bool date time timestamp float real double \
    numeric decimal serial blob json jsonb uuid";
const QML_KEYWORDS: &str = "import property signal readonly required default alias function var let const if else for while \
    return switch case break continue new typeof in of component pragma on enum";
const QML_TYPES: &str = "int real double bool string var list url color point rect size date";
const CSS_KEYWORDS: &str = "important media import keyframes font-face supports charset from to and not only";
const MAKE_KEYWORDS: &str = "ifeq ifneq ifdef ifndef else endif include define endef export override";
const DOCKER_KEYWORDS: &str = "FROM RUN CMD LABEL EXPOSE ENV ADD COPY ENTRYPOINT VOLUME USER WORKDIR ARG ONBUILD STOPSIGNAL \
    HEALTHCHECK SHELL AS";

type WordSet = HashSet<&'static str>;

fn words(list: &'static str) -> WordSet {
    list.split_whitespace().collect()
}

#[derive(Default)]
struct Rules {
    keywords: WordSet,
    types: WordSet,
    constants: WordSet,
    line_comment: &'static str,
    line_comment2: &'static str,
    block_start: &'static str,
    block_end: &'static str,
    triple_quotes: bool,
    backtick_strings: bool,
    no_single_quotes: bool,
    decorators: bool,
    dollar_variables: bool,
    keys_before_colon: bool,
    case_insensitive: bool,
    no_capitalized_types: bool,
    css_idents: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Plain,
    Markdown,
    Markup,
    Yaml,
    Ini,
    Diff,
    Code,
}

/// The rules for one language.
pub struct Highlighter {
    language: String,
    mode: Mode,
    rules: Rules,
}

impl Highlighter {
    pub fn new(language: &str) -> Self {
        let mode = match language {
            "markdown" => Mode::Markdown,
            "html" => Mode::Markup,
            "yaml" => Mode::Yaml,
            "toml" => Mode::Ini,
            "diff" => Mode::Diff,
            "" | "plain" => Mode::Plain,
            _ => Mode::Code,
        };
        let mut r = Rules::default();
        let c_like = |r: &mut Rules| {
            r.line_comment = "//";
            r.block_start = "/*";
            r.block_end = "*/";
        };
        let unite = |set: &mut WordSet, list: &'static str| set.extend(list.split_whitespace());
        match language {
            "python" => {
                r.keywords = words(PY_KEYWORDS);
                r.constants = words(PY_CONSTANTS);
                r.types = words(PY_TYPES);
                r.line_comment = "#";
                r.triple_quotes = true;
                r.decorators = true;
            }
            "javascript" | "typescript" => {
                c_like(&mut r);
                r.keywords = words(JS_KEYWORDS);
                if language == "typescript" {
                    unite(&mut r.keywords, TS_EXTRA);
                    r.types = words(TS_TYPES);
                }
                r.constants = words(JS_CONSTANTS);
                r.backtick_strings = true;
                r.decorators = true;
            }
            "json" => {
                r.constants = words("true false null");
                r.keys_before_colon = true;
                r.no_capitalized_types = true;
                r.line_comment = "//";
            }
            "c" => {
                c_like(&mut r);
                r.keywords = words(C_KEYWORDS);
                r.types = words(C_TYPES);
                r.constants = words("NULL true false EOF stdin stdout stderr");
                r.line_comment2 = "#";
            }
            "cpp" => {
                c_like(&mut r);
                r.keywords = words(CPP_KEYWORDS);
                r.types = words(CPP_TYPES);
                r.constants = words("nullptr NULL true false");
                r.line_comment2 = "#";
            }
            "csharp" => {
                c_like(&mut r);
                r.keywords = words(CS_KEYWORDS);
                r.types = words(CS_TYPES);
                r.constants = words("true false null");
            }
            "java" => {
                c_like(&mut r);
                r.keywords = words(JAVA_KEYWORDS);
                r.types = words(JAVA_TYPES);
                r.constants = words("true false null");
                r.decorators = true;
            }
            "kotlin" => {
                c_like(&mut r);
                r.keywords = words(KOTLIN_KEYWORDS);
                r.types = words("Int Long Short Byte Float Double Boolean Char String Unit Any Nothing List Map");
                r.constants = words("true false null");
                r.decorators = true;
            }
            "go" => {
                c_like(&mut r);
                r.keywords = words(GO_KEYWORDS);
                r.types = words(GO_TYPES);
                r.constants = words(GO_CONSTANTS);
                r.backtick_strings = true;
            }
            "rust" => {
                c_like(&mut r);
                r.keywords = words(RUST_KEYWORDS);
                r.types = words(RUST_TYPES);
                r.constants = words(RUST_CONSTANTS);
                r.no_single_quotes = true; // lifetimes, 'a
            }
            "swift" => {
                c_like(&mut r);
                r.keywords = words(SWIFT_KEYWORDS);
                r.types = words("Int Double Float Bool String Character Array Dictionary Set Optional Void");
                r.constants = words("true false nil");
                r.decorators = true;
            }
            "php" => {
                c_like(&mut r);
                r.line_comment2 = "#";
                r.keywords = words(PHP_KEYWORDS);
                r.constants = words("true false null TRUE FALSE NULL");
                r.dollar_variables = true;
            }
            "ruby" => {
                r.line_comment = "#";
                r.keywords = words(RUBY_KEYWORDS);
                r.constants = words("true false nil");
                r.decorators = true; // @instance variables
            }
            "lua" => {
                r.line_comment = "--";
                r.block_start = "--[[";
                r.block_end = "]]";
                r.keywords = words(LUA_KEYWORDS);
                r.constants = words(LUA_CONSTANTS);
                r.types = words("print pairs ipairs require table string math os io type tostring tonumber");
            }
            "sql" => {
                r.line_comment = "--";
                r.block_start = "/*";
                r.block_end = "*/";
                r.keywords = words(SQL_KEYWORDS);
                r.types = words(SQL_TYPES);
                r.constants = words("null true false");
                r.case_insensitive = true;
                r.no_capitalized_types = true;
            }
            "qml" => {
                c_like(&mut r);
                r.keywords = words(QML_KEYWORDS);
                r.types = words(QML_TYPES);
                r.constants = words("true false null undefined parent");
                r.keys_before_colon = true;
                r.backtick_strings = true;
            }
            "css" => {
                r.block_start = "/*";
                r.block_end = "*/";
                r.line_comment = "//"; // SCSS and Less
                r.keywords = words(CSS_KEYWORDS);
                r.keys_before_colon = true;
                r.decorators = true; // @media, @import
                r.no_capitalized_types = true;
                r.css_idents = true;
            }
            "shell" | "makefile" | "dockerfile" => {
                r.line_comment = "#";
                r.keywords = words(SHELL_KEYWORDS);
                r.types = words(SHELL_BUILTINS);
                r.dollar_variables = true;
                r.no_capitalized_types = true;
                if language == "makefile" {
                    unite(&mut r.keywords, MAKE_KEYWORDS);
                }
                if language == "dockerfile" {
                    unite(&mut r.keywords, DOCKER_KEYWORDS);
                }
            }
            _ => {}
        }
        Highlighter { language: language.to_string(), mode, rules: r }
    }

    pub fn language(&self) -> &str {
        &self.language
    }

    /// Colours one line (no trailing newline). Spans are BYTE ranges into `line`, non-overlapping,
    /// sorted by start, with later paints already flattened over earlier ones. `out` is cleared
    /// first. Returns the state for the next line.
    pub fn highlight_line(
        &self,
        line: &str,
        state_in: LineState,
        out: &mut Vec<(Range<usize>, Kind)>,
    ) -> LineState {
        out.clear();
        if self.mode == Mode::Plain {
            return 0;
        }
        SCRATCH.with(|s| {
            let mut s = s.borrow_mut();
            let n = line.len();
            s.kinds.clear();
            s.kinds.resize(n, 0);
            let state = match self.mode {
                Mode::Plain => 0,
                Mode::Code => self.code(line, state_in, &mut s.kinds),
                Mode::Markdown => markdown(line, state_in, &mut s),
                Mode::Markup => markup(line, state_in, &mut s.kinds),
                Mode::Yaml => {
                    yaml(line, &mut s.kinds);
                    0
                }
                Mode::Ini => {
                    ini(line, &mut s.kinds);
                    0
                }
                Mode::Diff => {
                    diff(line, &mut s.kinds);
                    0
                }
            };
            // Flatten the per-byte kinds into spans.
            let k = &s.kinds;
            let mut i = 0;
            while i < n {
                let v = k[i];
                if v == 0 {
                    i += 1;
                    continue;
                }
                let start = i;
                while i < n && k[i] == v {
                    i += 1;
                }
                out.push((start..i, ALL_KINDS[v as usize - 1]));
            }
            state
        })
    }

    fn code(&self, text: &str, state_in: LineState, k: &mut [u8]) -> LineState {
        let r = &self.rules;
        let b = text.as_bytes();
        let n = b.len();
        let mut state: LineState = 0;
        let mut i = 0;

        match state_in {
            IN_BLOCK_COMMENT => {
                i = close_from(text, k, 0, 0, r.block_end, Kind::Comment, IN_BLOCK_COMMENT, false, &mut state);
            }
            IN_TRIPLE_DOUBLE => {
                i = close_from(text, k, 0, 0, "\"\"\"", Kind::String, IN_TRIPLE_DOUBLE, false, &mut state);
            }
            IN_TRIPLE_SINGLE => {
                i = close_from(text, k, 0, 0, "'''", Kind::String, IN_TRIPLE_SINGLE, false, &mut state);
            }
            IN_BACKTICK => {
                i = close_from(text, k, 0, 0, "`", Kind::String, IN_BACKTICK, true, &mut state);
            }
            _ => {}
        }

        while i < n {
            let c = char_at(text, i);

            if !r.block_start.is_empty() && b[i..].starts_with(r.block_start.as_bytes()) {
                // The search starts after the opening marker, so "/*/" stays open.
                i = close_from(
                    text,
                    k,
                    i,
                    i + r.block_start.len(),
                    r.block_end,
                    Kind::Comment,
                    IN_BLOCK_COMMENT,
                    false,
                    &mut state,
                );
                continue;
            }
            if (!r.line_comment.is_empty() && b[i..].starts_with(r.line_comment.as_bytes()))
                || (!r.line_comment2.is_empty() && b[i..].starts_with(r.line_comment2.as_bytes()))
            {
                paint(k, i, n - i, Kind::Comment);
                return state;
            }
            if r.triple_quotes && (b[i..].starts_with(b"\"\"\"") || b[i..].starts_with(b"'''")) {
                let dq = c == '"';
                let delim = if dq { "\"\"\"" } else { "'''" };
                let start = i;
                match text[i + 3..].find(delim) {
                    None => {
                        paint(k, start, n - start, Kind::String);
                        return if dq { IN_TRIPLE_DOUBLE } else { IN_TRIPLE_SINGLE };
                    }
                    Some(a) => {
                        let at = i + 3 + a;
                        paint(k, start, at + 3 - start, Kind::String);
                        i = at + 3;
                        continue;
                    }
                }
            }
            if c == '"' || (c == '\'' && !r.no_single_quotes) || (c == '`' && r.backtick_strings) {
                let q = c as u8;
                let start = i;
                let mut j = i + 1;
                let mut closed = false;
                while j < n {
                    let d = b[j];
                    if d == b'\\' && j + 1 < n {
                        j += 2;
                        continue;
                    }
                    if d == q {
                        closed = true;
                        j += 1;
                        break;
                    }
                    j += 1;
                }
                let mut kind = Kind::String;
                if closed && r.keys_before_colon && next_non_space(text, j) == ':' {
                    kind = Kind::Property;
                }
                paint(k, start, j - start, kind);
                // Escapes stand out inside the string.
                if kind == Kind::String {
                    let mut e = start + 1;
                    while e + 1 < j {
                        if b[e] == b'\\' {
                            let l = text[e + 1..].chars().next().map_or(1, char::len_utf8);
                            paint(k, e, 1 + l, Kind::Escape);
                            e += 1 + l;
                        } else {
                            e += 1;
                        }
                    }
                }
                if !closed && c == '`' {
                    return IN_BACKTICK;
                }
                i = j;
                continue;
            }
            if is_digit(c) || (c == '.' && i + 1 < n && b[i + 1].is_ascii_digit()) {
                let start = i;
                i += c.len_utf8();
                while i < n {
                    let d = char_at(text, i);
                    if d.is_alphanumeric() || d == '.' || d == '_' {
                        i += d.len_utf8();
                    } else if (d == '+' || d == '-')
                        && (b[i - 1] == b'e' || b[i - 1] == b'E')
                        && !(b[start] == b'0' && start + 1 < n && (b[start + 1] | 0x20) == b'x')
                    {
                        i += 1;
                    } else {
                        break;
                    }
                }
                paint(k, start, i - start, Kind::Number);
                continue;
            }
            if r.dollar_variables && c == '$' && i + 1 < n {
                let start = i;
                let mut j = i + 1;
                let cj = char_at(text, j);
                if cj == '{' || cj == '(' {
                    let close = if cj == '{' { '}' } else { ')' };
                    j = match text[j..].find(close) {
                        Some(a) => j + a + 1,
                        None => n,
                    };
                } else if is_ident_start(cj) {
                    while j < n && is_ident_char(char_at(text, j)) {
                        j += char_at(text, j).len_utf8();
                    }
                } else {
                    j += cj.len_utf8(); // $1, $@, $?, $$
                }
                paint(k, start, j - start, Kind::Property);
                i = j;
                continue;
            }
            if r.decorators && c == '@' && i + 1 < n {
                let nc = char_at(text, i + 1);
                if is_ident_start(nc) || nc == '@' {
                    let start = i;
                    i += 1;
                    while i < n {
                        let d = char_at(text, i);
                        if is_ident_char(d) || d == '.' || d == '@' || d == '-' {
                            i += d.len_utf8();
                        } else {
                            break;
                        }
                    }
                    paint(k, start, i - start, Kind::Decorator);
                    continue;
                }
            }
            if is_ident_start(c) {
                let start = i;
                while i < n {
                    let d = char_at(text, i);
                    if is_ident_char(d) || (r.css_idents && d == '-') {
                        i += d.len_utf8();
                    } else {
                        break;
                    }
                }
                let word = &text[start..i];
                let lower;
                let key: &str = if r.case_insensitive {
                    lower = word.to_lowercase();
                    &lower
                } else {
                    word
                };
                let after = next_non_space(text, i);
                let before_colon = after == ':' && !(i + 1 < n && b[i] == b':' && b[i + 1] == b':');

                if r.keywords.contains(key) {
                    paint(k, start, i - start, Kind::Keyword);
                } else if r.constants.contains(key) {
                    paint(k, start, i - start, Kind::Constant);
                } else if r.types.contains(key) {
                    paint(k, start, i - start, Kind::Type);
                } else if after == '(' {
                    paint(k, start, i - start, Kind::Function);
                } else if r.keys_before_colon && before_colon {
                    paint(k, start, i - start, Kind::Property);
                } else if !r.no_capitalized_types
                    && c.is_uppercase()
                    && word.len() > c.len_utf8()
                    && word.chars().any(char::is_lowercase)
                {
                    paint(k, start, i - start, Kind::Type);
                }
                continue;
            }
            if "+-*/%=<>!&|^~?:".contains(c) {
                paint(k, i, 1, Kind::Operator);
                i += 1;
                continue;
            }
            i += c.len_utf8();
        }
        state
    }
}

/// Finishes a construct opened on an earlier line (or this one). Returns the index to go on from.
#[allow(clippy::too_many_arguments)]
fn close_from(
    text: &str,
    k: &mut [u8],
    from: usize,
    search_from: usize,
    end: &str,
    kind: Kind,
    open_state: LineState,
    escapes: bool,
    state: &mut LineState,
) -> usize {
    let n = text.len();
    let b = text.as_bytes();
    let mut at = search_from;
    loop {
        match text.get(at..).and_then(|t| t.find(end)) {
            None => {
                paint(k, from, n - from, kind);
                *state = open_state;
                return n;
            }
            Some(a) => {
                let pos = at + a;
                if escapes && pos > 0 && b[pos - 1] == b'\\' {
                    at = pos + 1;
                    continue;
                }
                paint(k, from, pos + end.len() - from, kind);
                return pos + end.len();
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Shared helpers
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
struct Scratch {
    kinds: Vec<u8>,
    taken: Vec<bool>,
}

thread_local! {
    static SCRATCH: RefCell<Scratch> = RefCell::new(Scratch::default());
}

#[inline]
fn paint(k: &mut [u8], start: usize, len: usize, kind: Kind) {
    let end = (start + len).min(k.len());
    if len == 0 || start >= end {
        return;
    }
    k[start..end].fill(kind as u8 + 1);
}

#[inline]
fn char_at(s: &str, i: usize) -> char {
    s[i..].chars().next().unwrap_or('\0')
}

#[inline]
fn prev_char(s: &str, i: usize) -> Option<char> {
    s[..i].chars().next_back()
}

#[inline]
fn is_digit(c: char) -> bool {
    c.is_ascii_digit() || (!c.is_ascii() && c.is_numeric())
}

#[inline]
fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

#[inline]
fn is_ident_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

#[inline]
fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// First non-space char at or after `from`, or '\0'.
fn next_non_space(text: &str, from: usize) -> char {
    text[from..].chars().find(|c| !c.is_whitespace()).unwrap_or('\0')
}

/// Byte index after up to `max` leading whitespace chars (regex `^\s{0,max}`).
fn skip_ws_max(text: &str, max: usize) -> usize {
    let mut i = 0;
    for (count, c) in text.chars().enumerate() {
        if count >= max || !c.is_whitespace() {
            break;
        }
        i += c.len_utf8();
    }
    i
}

fn skip_ws(text: &str, from: usize) -> usize {
    let mut i = from;
    for c in text[from..].chars() {
        if !c.is_whitespace() {
            break;
        }
        i += c.len_utf8();
    }
    i
}

fn word_boundary(text: &str, pos: usize) -> bool {
    let a = prev_char(text, pos).is_some_and(is_word);
    let b = text[pos..].chars().next().is_some_and(is_word);
    a != b
}

/// A quoted scalar: "..." with backslash escapes, or '...'. Returns the end.
fn quoted(text: &str, p: usize) -> Option<usize> {
    let b = text.as_bytes();
    let n = b.len();
    match b[p] {
        b'"' => {
            let mut j = p + 1;
            while j < n {
                match b[j] {
                    b'\\' => {
                        if j + 1 >= n {
                            return None;
                        }
                        j += 1 + char_at(text, j + 1).len_utf8();
                    }
                    b'"' => return Some(j + 1),
                    _ => j += 1,
                }
            }
            None
        }
        b'\'' => text[p + 1..].find('\'').map(|a| p + 1 + a + 1),
        _ => None,
    }
}

/// `(?<![\w.])(-?\d[class]*)(?!forbidden)` with the backtracking of the regex.
fn number_at(text: &str, p: usize, class: fn(u8) -> bool, forbid_dot: bool) -> Option<usize> {
    let b = text.as_bytes();
    let n = b.len();
    if let Some(c) = prev_char(text, p) {
        if is_word(c) || c == '.' {
            return None;
        }
    }
    let mut q = p;
    if b[q] == b'-' {
        q += 1;
    }
    if q >= n || !b[q].is_ascii_digit() {
        return None;
    }
    let dstart = q;
    let mut r = q + 1;
    while r < n && class(b[r]) {
        r += 1;
    }
    let mut e = r;
    loop {
        let ok = e >= n || {
            let ch = char_at(text, e);
            !(is_word(ch) || (forbid_dot && ch == '.'))
        };
        if ok {
            return Some(e);
        }
        if e <= dstart + 1 {
            return None;
        }
        e -= 1;
    }
}

fn keyword_at(text: &str, p: usize, list: &[&str]) -> Option<usize> {
    if !word_boundary(text, p) {
        return None;
    }
    for kw in list {
        if text[p..].starts_with(kw) && word_boundary(text, p + kw.len()) {
            return Some(p + kw.len());
        }
    }
    None
}

// ---------------------------------------------------------------------------------------------
// Markdown
// ---------------------------------------------------------------------------------------------

/// `^\s{0,3}(```|~~~)` -> the fence character.
fn fence_char(text: &str) -> Option<char> {
    let rest = &text[skip_ws_max(text, 3)..];
    if rest.starts_with("```") {
        Some('`')
    } else if rest.starts_with("~~~") {
        Some('~')
    } else {
        None
    }
}

/// `^\s{0,3}(#{1,6})(\s|$)` -> the level.
fn heading_level(text: &str) -> Option<usize> {
    let i = skip_ws_max(text, 3);
    let b = text.as_bytes();
    let mut j = i;
    while j < b.len() && b[j] == b'#' {
        j += 1;
    }
    let k = j - i;
    if (1..=6).contains(&k) && (j == b.len() || char_at(text, j).is_whitespace()) {
        Some(k)
    } else {
        None
    }
}

/// `^\s{0,3}([-*_])(\s*\1){2,}\s*$`
fn is_rule(text: &str) -> bool {
    let rest = &text[skip_ws_max(text, 3)..];
    let Some(c) = rest.chars().next().filter(|c| matches!(c, '-' | '*' | '_')) else {
        return false;
    };
    let mut count = 0;
    for ch in rest.chars() {
        if ch == c {
            count += 1;
        } else if !ch.is_whitespace() {
            return false;
        }
    }
    count >= 3
}

/// `^\s{0,3}(=+|-+)\s*$`
fn is_setext(text: &str) -> bool {
    let rest = &text[skip_ws_max(text, 3)..];
    let Some(c) = rest.chars().next().filter(|c| matches!(c, '=' | '-')) else {
        return false;
    };
    let trimmed = rest.trim_start_matches(c);
    trimmed.chars().all(char::is_whitespace)
}

/// `^\s*(>+\s?)+` -> end.
fn quote_end(text: &str) -> Option<usize> {
    let b = text.as_bytes();
    let mut i = skip_ws(text, 0);
    if i >= b.len() || b[i] != b'>' {
        return None;
    }
    while i < b.len() && b[i] == b'>' {
        while i < b.len() && b[i] == b'>' {
            i += 1;
        }
        if i < b.len() {
            let c = char_at(text, i);
            if c.is_whitespace() {
                i += c.len_utf8();
            }
        }
    }
    Some(i)
}

/// `^\s*([-*+]|\d+[.)])\s+(\[[ xX]\]\s)?` -> (marker range, checkbox range, end).
fn list_at(text: &str) -> Option<(Range<usize>, Range<usize>, usize)> {
    let b = text.as_bytes();
    let n = b.len();
    let i = skip_ws(text, 0);
    if i >= n {
        return None;
    }
    let mut j = i;
    if matches!(b[i], b'-' | b'*' | b'+') {
        j += 1;
    } else if b[i].is_ascii_digit() {
        while j < n && b[j].is_ascii_digit() {
            j += 1;
        }
        if j < n && (b[j] == b'.' || b[j] == b')') {
            j += 1;
        } else {
            return None;
        }
    } else {
        return None;
    }
    let marker = i..j;
    let ws_end = skip_ws(text, j);
    if ws_end == j {
        return None;
    }
    let mut end = ws_end;
    let mut check = ws_end..ws_end;
    let t = &b[ws_end..];
    if t.len() >= 4 && t[0] == b'[' && matches!(t[1], b' ' | b'x' | b'X') && t[2] == b']' {
        if let Some(c) = text[ws_end + 3..].chars().next().filter(|c| c.is_whitespace()) {
            end = ws_end + 3 + c.len_utf8();
            check = ws_end..end;
        }
    }
    Some((marker, check, end))
}

fn markdown(text: &str, state_in: LineState, s: &mut Scratch) -> LineState {
    let n = text.len();
    if state_in == IN_FENCE_BACKTICK || state_in == IN_FENCE_TILDE {
        let want = if state_in == IN_FENCE_BACKTICK { '`' } else { '~' };
        let closes = fence_char(text) == Some(want);
        paint(&mut s.kinds, 0, n, Kind::Code);
        return if closes { 0 } else { state_in };
    }
    if let Some(ch) = fence_char(text) {
        paint(&mut s.kinds, 0, n, Kind::Code);
        return if ch == '`' { IN_FENCE_BACKTICK } else { IN_FENCE_TILDE };
    }
    if let Some(level) = heading_level(text) {
        let kind = match level {
            1 => Kind::Heading1,
            2 => Kind::Heading2,
            _ => Kind::Heading3,
        };
        paint(&mut s.kinds, 0, n, kind);
        return 0;
    }
    if is_rule(text) || is_setext(text) {
        paint(&mut s.kinds, 0, n, Kind::Rule);
        return 0;
    }

    let mut content_start = 0;
    if let Some(end) = quote_end(text) {
        paint(&mut s.kinds, 0, n, Kind::Quote);
        paint(&mut s.kinds, 0, end, Kind::ListMarker);
        content_start = end;
    }
    // The C++ matches `^...` at an offset, where `^` can only match at 0: a list inside a quote
    // is therefore never recognised. Kept the same.
    if content_start == 0 {
        if let Some((marker, check, end)) = list_at(text) {
            paint(&mut s.kinds, marker.start, marker.len(), Kind::ListMarker);
            if !check.is_empty() {
                paint(&mut s.kinds, check.start, check.len(), Kind::Keyword);
            }
            content_start = end;
        }
    }
    markdown_inline(text, content_start, s);
    0
}

fn merge_emphasis(existing: u8, add: Kind) -> u8 {
    let rank = |v: u8| -> u8 {
        if v == Kind::Strike as u8 + 1 {
            3
        } else if v == Kind::Bold as u8 + 1 {
            2
        } else if v == Kind::Italic as u8 + 1 {
            1
        } else {
            0
        }
    };
    if rank(add as u8 + 1) >= rank(existing) {
        add as u8 + 1
    } else {
        existing
    }
}

/// `(`+)(.+?)\1` from `p`: end of the match.
fn code_span_at(text: &str, p: usize) -> Option<usize> {
    let b = text.as_bytes();
    let n = b.len();
    let mut run = 0;
    while p + run < n && b[p + run] == b'`' {
        run += 1;
    }
    for kk in (1..=run).rev() {
        if p + kk >= n {
            continue;
        }
        let q0 = p + kk + char_at(text, p + kk).len_utf8();
        let mut q = q0;
        while q + kk <= n {
            if b[q] == b'`' && b[q..q + kk].iter().all(|&x| x == b'`') {
                return Some(q + kk);
            }
            q += 1;
        }
    }
    None
}

/// `!?\[([^\]]*)\]\(([^)\s]*)(\s+"[^"]*")?\)` -> (end, group 1 range).
fn link_at(text: &str, p: usize) -> Option<(usize, Range<usize>)> {
    let b = text.as_bytes();
    let n = b.len();
    let mut q = p;
    if b[q] == b'!' {
        q += 1;
    }
    if q >= n || b[q] != b'[' {
        return None;
    }
    let close = q + 1 + text[q + 1..].find(']')?;
    let g1 = q + 1..close;
    let mut j = close + 1;
    if j >= n || b[j] != b'(' {
        return None;
    }
    j += 1;
    while j < n && b[j] != b')' && !char_at(text, j).is_whitespace() {
        j += char_at(text, j).len_utf8();
    }
    if j < n && b[j] == b')' {
        return Some((j + 1, g1));
    }
    let ws_end = skip_ws(text, j);
    if ws_end == j || ws_end >= n || b[ws_end] != b'"' {
        return None;
    }
    let q2 = ws_end + 1 + text[ws_end + 1..].find('"')?;
    if q2 + 1 < n && b[q2 + 1] == b')' { Some((q2 + 2, g1)) } else { None }
}

/// `<(https?://[^>]+)>|\bhttps?://[^\s)>\]]+` -> end.
fn auto_link_at(text: &str, p: usize) -> Option<usize> {
    let b = text.as_bytes();
    let n = b.len();
    let scheme = |from: usize| -> Option<usize> {
        let t = &b[from..];
        if !t.starts_with(b"http") {
            return None;
        }
        let mut j = from + 4;
        if j < n && b[j] == b's' {
            j += 1;
        }
        if b[j..].starts_with(b"://") { Some(j + 3) } else { None }
    };
    if b[p] == b'<' {
        let j = scheme(p + 1)?;
        let gt = j + text[j..].find('>')?;
        if gt > j {
            return Some(gt + 1);
        }
        return None;
    }
    if b[p] == b'h' && !prev_char(text, p).is_some_and(is_word) {
        let j = scheme(p)?;
        let mut e = j;
        for c in text[j..].chars() {
            if c.is_whitespace() || matches!(c, ')' | '>' | ']') {
                break;
            }
            e += c.len_utf8();
        }
        if e > j {
            return Some(e);
        }
    }
    None
}

/// `(d)(?=\S)(.+?)(?<=\S)\1` for `d` in `**`, `__`, `~~`.
fn delim_span(text: &str, p: usize, d: &str) -> Option<usize> {
    let b = text.as_bytes();
    let n = b.len();
    let a = p + d.len();
    if a >= n {
        return None;
    }
    let first = char_at(text, a);
    if first.is_whitespace() {
        return None;
    }
    let mut q = a + first.len_utf8();
    while q < n {
        if b[q..].starts_with(d.as_bytes()) && !prev_char(text, q).is_some_and(char::is_whitespace) {
            return Some(q + d.len());
        }
        q += 1;
    }
    None
}

/// `(?<![*_\w])([*_])(?=\S)(.+?)(?<=\S)\1(?![*_\w])`
fn italic_span(text: &str, p: usize) -> Option<usize> {
    let b = text.as_bytes();
    let n = b.len();
    let m = b[p];
    if let Some(c) = prev_char(text, p) {
        if c == '*' || c == '_' || is_word(c) {
            return None;
        }
    }
    let a = p + 1;
    if a >= n {
        return None;
    }
    let first = char_at(text, a);
    if first.is_whitespace() {
        return None;
    }
    let mut q = a + first.len_utf8();
    while q < n {
        if b[q] == m && !prev_char(text, q).is_some_and(char::is_whitespace) {
            let next_ok = match text[q + 1..].chars().next() {
                None => true,
                Some(c) => !(c == '*' || c == '_' || is_word(c)),
            };
            if next_ok {
                return Some(q + 1);
            }
        }
        q += 1;
    }
    None
}

fn markdown_inline(text: &str, from: usize, s: &mut Scratch) {
    let b = text.as_bytes();
    let n = b.len();
    let Scratch { kinds: k, taken } = s;
    // Everything that is code is claimed first, so "*" inside `a * b` is not taken for emphasis.
    taken.clear();
    taken.resize(n, false);

    fn claim(taken: &mut [bool], start: usize, end: usize) {
        let end = end.min(taken.len());
        taken[start..end].fill(true);
    }
    fn free(taken: &[bool], start: usize, end: usize) -> bool {
        !taken[start..end.min(taken.len())].iter().any(|&t| t)
    }

    // Inline code.
    let mut p = from;
    while p < n {
        if b[p] == b'`' {
            if let Some(end) = code_span_at(text, p) {
                paint(k, p, end - p, Kind::Code);
                claim(taken, p, end);
                p = end;
                continue;
            }
        }
        p += 1;
    }

    // Reference definition: [id]: url
    if from == 0 {
        let i = skip_ws(text, 0);
        if i < n && b[i] == b'[' {
            if let Some(a) = text[i + 1..].find(']').filter(|&a| a > 0) {
                let j = i + 1 + a + 1;
                if j < n && b[j] == b':' {
                    let w = skip_ws(text, j + 1);
                    if w > j + 1 {
                        let mut e = w;
                        for c in text[w..].chars() {
                            if c.is_whitespace() {
                                break;
                            }
                            e += c.len_utf8();
                        }
                        if e > w {
                            paint(k, 0, e, Kind::LinkUrl);
                            return;
                        }
                    }
                }
            }
        }
    }

    // Links and images.
    let mut p = from;
    while p < n {
        if (b[p] == b'[' || b[p] == b'!') && let Some((end, g1)) = link_at(text, p) {
            if free(taken, p, end) {
                paint(k, p, end - p, Kind::LinkUrl);
                paint(k, g1.start, g1.len(), Kind::Link);
                claim(taken, p, end);
            }
            p = end;
            continue;
        }
        p += 1;
    }
    // Bare and <angle> URLs.
    let mut p = from;
    while p < n {
        if (b[p] == b'<' || b[p] == b'h') && let Some(end) = auto_link_at(text, p) {
            if free(taken, p, end) {
                paint(k, p, end - p, Kind::Link);
                claim(taken, p, end);
            }
            p = end;
            continue;
        }
        p += 1;
    }

    // Emphasis. The C++ merges weights, so bold-italic is both; one Kind cannot say that, so the
    // strongest of Strike > Bold > Italic wins.
    let apply = |k: &mut [u8], span: &dyn Fn(usize) -> Option<usize>, trigger: &dyn Fn(u8) -> bool, kind: Kind| {
        let mut p = from;
        while p < n {
            if trigger(b[p]) && let Some(end) = span(p) {
                if free(taken, p, end) {
                    for v in &mut k[p..end] {
                        *v = merge_emphasis(*v, kind);
                    }
                }
                p = end;
                continue;
            }
            p += 1;
        }
    };
    apply(
        k,
        &|p| {
            if b[p..].starts_with(b"**") {
                delim_span(text, p, "**")
            } else if b[p..].starts_with(b"__") {
                delim_span(text, p, "__")
            } else {
                None
            }
        },
        &|c| c == b'*' || c == b'_',
        Kind::Bold,
    );
    apply(k, &|p| italic_span(text, p), &|c| c == b'*' || c == b'_', Kind::Italic);
    apply(k, &|p| if b[p..].starts_with(b"~~") { delim_span(text, p, "~~") } else { None }, &|c| c == b'~', Kind::Strike);

    // Table pipes.
    if text.trim_start().starts_with('|') {
        for p in from..n {
            if b[p] == b'|' && free(taken, p, p + 1) {
                paint(k, p, 1, Kind::ListMarker);
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// HTML / XML
// ---------------------------------------------------------------------------------------------

fn markup(text: &str, state_in: LineState, k: &mut [u8]) -> LineState {
    let b = text.as_bytes();
    let n = b.len();
    let mut i = 0;
    let mut in_tag = state_in == IN_MARKUP_TAG;

    if state_in == IN_MARKUP_COMMENT {
        match text.find("-->") {
            None => {
                paint(k, 0, n, Kind::Comment);
                return IN_MARKUP_COMMENT;
            }
            Some(at) => {
                paint(k, 0, at + 3, Kind::Comment);
                i = at + 3;
            }
        }
    }

    while i < n {
        let c = char_at(text, i);
        if !in_tag {
            if b[i..].starts_with(b"<!--") {
                match text[i + 4..].find("-->") {
                    None => {
                        paint(k, i, n - i, Kind::Comment);
                        return IN_MARKUP_COMMENT;
                    }
                    Some(a) => {
                        let at = i + 4 + a;
                        paint(k, i, at + 3 - i, Kind::Comment);
                        i = at + 3;
                        continue;
                    }
                }
            }
            if c == '<' && i + 1 < n {
                let nc = char_at(text, i + 1);
                if nc.is_alphabetic() || matches!(nc, '/' | '!' | '?') {
                    let start = i;
                    i += 1;
                    while i < n {
                        let d = char_at(text, i);
                        if d.is_alphanumeric() || matches!(d, '/' | '!' | '?' | ':' | '-' | '_' | '.') {
                            i += d.len_utf8();
                        } else {
                            break;
                        }
                    }
                    paint(k, start, i - start, Kind::Tag);
                    in_tag = true;
                    continue;
                }
            }
            if c == '&' {
                if let Some(a) = text[i..].find(';') {
                    let at = i + a;
                    if at > i && text[i..at].chars().count() < 12 {
                        paint(k, i, at + 1 - i, Kind::Escape);
                        i = at + 1;
                        continue;
                    }
                }
            }
            i += c.len_utf8();
            continue;
        }

        // Inside a tag: attributes, values, and the closing bracket.
        if c == '>' || ((c == '/' || c == '?') && i + 1 < n && b[i + 1] == b'>') {
            let length = if c == '>' { 1 } else { 2 };
            paint(k, i, length, Kind::Tag);
            i += length;
            in_tag = false;
            continue;
        }
        if c == '"' || c == '\'' {
            let end = match text[i + 1..].find(c) {
                None => n,
                Some(a) => i + 1 + a + 1,
            };
            paint(k, i, end - i, Kind::String);
            i = end;
            continue;
        }
        if c.is_alphabetic() || c == '_' || c == ':' || c == '@' {
            let start = i;
            while i < n {
                let d = char_at(text, i);
                if d.is_alphanumeric() || matches!(d, '-' | '_' | ':' | '.' | '@') {
                    i += d.len_utf8();
                } else {
                    break;
                }
            }
            paint(k, start, i - start, Kind::Attribute);
            continue;
        }
        i += c.len_utf8();
    }
    if in_tag { IN_MARKUP_TAG } else { 0 }
}

// ---------------------------------------------------------------------------------------------
// YAML
// ---------------------------------------------------------------------------------------------

/// `(\s|$)` at `pos`.
fn ws_or_end(text: &str, pos: usize) -> bool {
    pos >= text.len() || char_at(text, pos).is_whitespace()
}

/// After a key candidate ending at `e`: `\s*:(\s|$)`.
fn colon_after(text: &str, e: usize) -> bool {
    let s = skip_ws(text, e);
    s < text.len() && text.as_bytes()[s] == b':' && ws_or_end(text, s + 1)
}

/// `([^\s#:'"][^#:]*?|"[^"]*"|'[^']*')\s*:(\s|$)` starting at `i`: end of the key.
fn yaml_key_at(text: &str, i: usize) -> Option<usize> {
    let b = text.as_bytes();
    let n = b.len();
    if i >= n {
        return None;
    }
    let c = char_at(text, i);
    if !(c.is_whitespace() || matches!(c, '#' | ':' | '\'' | '"')) {
        let mut e = i + c.len_utf8();
        loop {
            if colon_after(text, e) {
                return Some(e);
            }
            if e >= n {
                break;
            }
            let d = char_at(text, e);
            if d == '#' || d == ':' {
                break;
            }
            e += d.len_utf8();
        }
    }
    if c == '"' || c == '\'' {
        if let Some(a) = text[i + 1..].find(c) {
            let e = i + 1 + a + 1;
            if colon_after(text, e) {
                return Some(e);
            }
        }
    }
    None
}

fn yaml(text: &str, k: &mut [u8]) {
    let b = text.as_bytes();
    let n = b.len();
    if (text.starts_with("---") || text.starts_with("...")) && text[3..].chars().all(char::is_whitespace) {
        paint(k, 0, n, Kind::Rule);
        return;
    }
    let mut value_start = 0;
    let lead = skip_ws(text, 0);
    // `^(\s*)(- )?key`: with the dash first, then without it.
    let mut found: Option<(Option<usize>, usize, usize)> = None;
    if b[lead..].starts_with(b"- ") {
        if let Some(e) = yaml_key_at(text, lead + 2) {
            found = Some((Some(lead), lead + 2, e));
        }
    }
    if found.is_none() {
        if let Some(e) = yaml_key_at(text, lead) {
            found = Some((None, lead, e));
        }
    }
    if let Some((dash, ks, ke)) = found {
        if let Some(d) = dash {
            paint(k, d, 1, Kind::ListMarker);
        }
        paint(k, ks, ke - ks, Kind::Property);
        value_start = ke + 1;
        while value_start < n && !text.is_char_boundary(value_start) {
            value_start += 1;
        }
    } else if b.get(lead) == Some(&b'-') && ws_or_end(text, lead + 1) {
        paint(k, lead, 1, Kind::ListMarker);
        value_start = lead + 1;
    }
    value_start = value_start.min(n);

    let mut p = value_start;
    while p < n {
        let c = char_at(text, p);
        let step = c.len_utf8();
        let hit: Option<(usize, Kind)> = match c {
            '"' | '\'' => quoted(text, p).map(|e| (e, Kind::String)),
            '-' | '0'..='9' => number_at(text, p, |x| x.is_ascii_digit() || matches!(x, b'_' | b'.' | b'e' | b'E' | b'+' | b'-'), true)
                .map(|e| (e, Kind::Number)),
            't' | 'f' | 'y' | 'n' | 'o' | 'T' | 'F' | 'N' | '~' => keyword_at(
                text,
                p,
                &["true", "false", "yes", "no", "on", "off", "null", "True", "False", "Null", "NULL", "~"],
            )
            .map(|e| (e, Kind::Constant)),
            '&' | '*' => {
                let mut e = p + 1;
                for d in text[e..].chars() {
                    if is_word(d) || d == '-' {
                        e += d.len_utf8();
                    } else {
                        break;
                    }
                }
                if e > p + 1 { Some((e, Kind::Decorator)) } else { None }
            }
            '!' if b.get(p + 1) == Some(&b'!') => {
                let mut e = p + 2;
                for d in text[e..].chars() {
                    if is_word(d) {
                        e += d.len_utf8();
                    } else {
                        break;
                    }
                }
                if e > p + 2 { Some((e, Kind::Type)) } else { None }
            }
            _ => None,
        };
        match hit {
            Some((e, kind)) => {
                paint(k, p, e - p, kind);
                p = e;
            }
            None => p += step,
        }
    }

    // A # inside a quoted string is not a comment. The regex consumes the rest of the line at
    // its first match, so only the first "#" after whitespace (or at the start) is considered.
    for (idx, c) in text.char_indices() {
        if c != '#' {
            continue;
        }
        if idx == 0 || prev_char(text, idx).is_some_and(char::is_whitespace) {
            if !(k[idx] == Kind::String as u8 + 1 && idx > 0) {
                paint(k, idx, n - idx, Kind::Comment);
            }
            break;
        }
    }
}

// ---------------------------------------------------------------------------------------------
// TOML / INI
// ---------------------------------------------------------------------------------------------

/// `^\s*\[\[?[^\]]*\]\]?\s*$`
fn is_ini_section(text: &str) -> bool {
    let b = text.as_bytes();
    let i = skip_ws(text, 0);
    if i >= b.len() || b[i] != b'[' {
        return false;
    }
    let mut j = i + 1;
    if j < b.len() && b[j] == b'[' {
        j += 1;
    }
    let Some(a) = text[j..].find(']') else { return false };
    let mut r = j + a + 1;
    if r < b.len() && b[r] == b']' {
        r += 1;
    }
    text[r..].chars().all(char::is_whitespace)
}

fn ini_key_char(c: char) -> bool {
    is_word(c) || matches!(c, '.' | '-' | '"' | '\'' | ' ')
}

/// `^\s*([\w.\-"' ]+?)\s*[=:]` -> (key range, end).
fn ini_key(text: &str) -> Option<(Range<usize>, usize)> {
    let b = text.as_bytes();
    let n = b.len();
    let start = skip_ws(text, 0);
    let try_from = |start: usize| -> Option<(Range<usize>, usize)> {
        if start >= n {
            return None;
        }
        let c = char_at(text, start);
        if !ini_key_char(c) {
            return None;
        }
        let mut e = start + c.len_utf8();
        loop {
            let s = skip_ws(text, e);
            if s < n && (b[s] == b'=' || b[s] == b':') {
                return Some((start..e, s + 1));
            }
            if e >= n {
                return None;
            }
            let d = char_at(text, e);
            if !ini_key_char(d) {
                return None;
            }
            e += d.len_utf8();
        }
    };
    if let Some(m) = try_from(start) {
        return Some(m);
    }
    // `\s*` gives back its last space to the key: "  = 1" has the key " ".
    if start > 0 && b[start - 1] == b' ' {
        return try_from(start - 1);
    }
    None
}

fn ini(text: &str, k: &mut [u8]) {
    let b = text.as_bytes();
    let n = b.len();
    let lead = skip_ws(text, 0);
    if lead < n && (b[lead] == b'#' || b[lead] == b';') {
        paint(k, 0, n, Kind::Comment);
        return;
    }
    if is_ini_section(text) {
        paint(k, 0, n, Kind::Section);
        return;
    }
    let mut from = 0;
    if let Some((key, end)) = ini_key(text) {
        paint(k, key.start, key.len(), Kind::Property);
        from = end;
        paint(k, from - 1, 1, Kind::Operator);
    }
    let mut p = from;
    while p < n {
        let c = char_at(text, p);
        let step = c.len_utf8();
        let hit: Option<(usize, Kind)> = if c == '"' || c == '\'' {
            quoted(text, p).map(|e| (e, Kind::String))
        } else if c == '-' || c.is_ascii_digit() {
            number_at(text, p, |x| x.is_ascii_digit() || matches!(x, b'_' | b'.' | b'e' | b'E' | b':' | b'+' | b'-'), false)
                .map(|e| (e, Kind::Number))
        } else if matches!(c, 't' | 'f' | 'y' | 'n' | 'o') {
            keyword_at(text, p, &["true", "false", "yes", "no", "on", "off"]).map(|e| (e, Kind::Constant))
        } else if c.is_whitespace() && b.get(p + step) == Some(&b'#') {
            Some((n, Kind::Comment))
        } else {
            None
        };
        match hit {
            Some((e, kind)) => {
                paint(k, p, e - p, kind);
                p = e;
            }
            None => p += step,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Diff
// ---------------------------------------------------------------------------------------------

fn diff(text: &str, k: &mut [u8]) {
    let n = text.len();
    if text.starts_with("+++") || text.starts_with("---") || text.starts_with("diff ") || text.starts_with("index ") {
        paint(k, 0, n, Kind::Bold);
    } else if text.starts_with("@@") {
        paint(k, 0, n, Kind::Decorator);
    } else if text.starts_with('+') {
        paint(k, 0, n, Kind::Added);
    } else if text.starts_with('-') {
        paint(k, 0, n, Kind::Removed);
    }
}

// ---------------------------------------------------------------------------------------------
// Styles
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub color: egui::Color32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub background: Option<egui::Color32>,
}

/// A palette entry: theme colour key, dark fallback, light fallback.
struct Palette(&'static str, [u8; 3], [u8; 3]);

const P_KEYWORD: Palette = Palette("magenta", [0xc6, 0x78, 0xdd], [0xa6, 0x26, 0xa4]);
const P_TYPE: Palette = Palette("yellow", [0xe5, 0xc0, 0x7b], [0xc1, 0x84, 0x01]);
const P_CONSTANT: Palette = Palette("orange", [0xd1, 0x9a, 0x66], [0x98, 0x68, 0x01]);
const P_STRING: Palette = Palette("green", [0x98, 0xc3, 0x79], [0x50, 0xa1, 0x4f]);
const P_FUNCTION: Palette = Palette("blue", [0x61, 0xaf, 0xef], [0x40, 0x78, 0xf2]);
const P_DECORATOR: Palette = Palette("cyan", [0x56, 0xb6, 0xc2], [0x01, 0x84, 0xbc]);
const P_PROPERTY: Palette = Palette("red", [0xe0, 0x6c, 0x75], [0xe4, 0x56, 0x49]);

/// Port of rebuildFormats(): vivid = fixed palette; otherwise theme colours by key with the same
/// fallbacks.
pub fn style_of(kind: Kind, theme: &Theme, vivid: bool) -> Style {
    let light = theme.is_light();
    let foreground = theme.foreground();
    let background = theme.background();
    let accent = theme.accent();
    let comment = blend(foreground, background, 0.48);

    let pick = |p: Palette| -> egui::Color32 {
        let rgb = if light { p.2 } else { p.1 };
        let fallback = egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
        if vivid { fallback } else { theme.value(p.0, fallback) }
    };
    let plain = |color: egui::Color32| Style {
        color,
        bold: false,
        italic: false,
        underline: false,
        strike: false,
        background: None,
    };
    let bold = |color| Style { bold: true, ..plain(color) };
    let italic = |color| Style { italic: true, ..plain(color) };

    match kind {
        Kind::Keyword => bold(pick(P_KEYWORD)),
        Kind::Type => plain(pick(P_TYPE)),
        Kind::Constant | Kind::Number | Kind::Attribute => plain(pick(P_CONSTANT)),
        Kind::String | Kind::Added => plain(pick(P_STRING)),
        Kind::Comment => italic(comment),
        Kind::Function => plain(pick(P_FUNCTION)),
        Kind::Decorator | Kind::Operator => plain(pick(P_DECORATOR)),
        Kind::Property | Kind::Tag | Kind::Removed => plain(pick(P_PROPERTY)),
        Kind::Escape => bold(pick(P_DECORATOR)),
        Kind::Heading1 => bold(accent),
        Kind::Heading2 | Kind::Section => bold(pick(P_TYPE)),
        Kind::Heading3 => bold(pick(P_FUNCTION)),
        Kind::Bold => bold(foreground),
        Kind::Italic => italic(foreground),
        Kind::Strike => Style { strike: true, ..plain(comment) },
        Kind::Code => Style { background: Some(theme.lighter_background()), ..plain(pick(P_STRING)) },
        Kind::Link => Style { underline: true, ..plain(pick(P_FUNCTION)) },
        Kind::LinkUrl => plain(comment),
        Kind::Quote => italic(blend(foreground, background, 0.3)),
        Kind::ListMarker => bold(accent),
        Kind::Rule => bold(comment),
    }
}

// ---------------------------------------------------------------------------------------------
// Detection and metadata
// ---------------------------------------------------------------------------------------------

pub fn language_for(file_name: &str, first_line: &str) -> &'static str {
    let base = file_name.rsplit('/').next().unwrap_or("");
    let name = base.to_lowercase();
    let suffix = match name.rfind('.') {
        Some(i) => &name[i + 1..],
        None => "",
    };

    let by_name = match name.as_str() {
        "makefile" | "gnumakefile" => Some("makefile"),
        "dockerfile" | "containerfile" => Some("dockerfile"),
        "pkgbuild" | ".bashrc" | ".zshrc" | ".profile" | ".bash_profile" | ".env" | "cmakelists.txt" => Some("shell"),
        ".gitconfig" | ".editorconfig" | "cargo.lock" => Some("toml"),
        "readme" => Some("markdown"),
        _ => None,
    };
    if let Some(l) = by_name {
        return l;
    }
    if name.starts_with("dockerfile") {
        return "dockerfile";
    }
    let by_suffix = match suffix {
        "md" | "markdown" | "mdown" | "mkd" => "markdown",
        "py" | "pyw" | "pyi" => "python",
        "js" | "mjs" | "cjs" | "jsx" => "javascript",
        "ts" | "tsx" | "mts" => "typescript",
        "json" | "jsonc" | "json5" | "geojson" | "ipynb" => "json",
        "html" | "htm" | "xhtml" | "xml" | "svg" | "vue" | "plist" | "ui" | "qrc" => "html",
        "css" | "scss" | "sass" | "less" => "css",
        "sh" | "bash" | "zsh" | "fish" | "ksh" => "shell",
        "c" => "c",
        "h" | "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" | "ino" => "cpp",
        "cs" => "csharp",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "go" => "go",
        "rs" => "rust",
        "swift" => "swift",
        "php" => "php",
        "rb" | "rake" | "gemspec" => "ruby",
        "lua" => "lua",
        "sql" => "sql",
        "qml" => "qml",
        "yaml" | "yml" => "yaml",
        "toml" | "ini" | "cfg" | "conf" | "desktop" | "service" | "properties" => "toml",
        "diff" | "patch" => "diff",
        "mk" | "pro" | "pri" => "makefile",
        _ => "",
    };
    if !by_suffix.is_empty() {
        return by_suffix;
    }

    if first_line.starts_with("#!") {
        if first_line.contains("python") {
            return "python";
        }
        if first_line.contains("node") || first_line.contains("deno") {
            return "javascript";
        }
        if first_line.contains("ruby") {
            return "ruby";
        }
        if first_line.contains("lua") {
            return "lua";
        }
        if first_line.contains("php") {
            return "php";
        }
        return "shell";
    }
    let fl = first_line.as_bytes();
    if first_line.starts_with("<?xml") || (fl.len() >= 9 && fl[..9].eq_ignore_ascii_case(b"<!DOCTYPE")) {
        return "html";
    }
    if first_line.starts_with("diff --git") {
        return "diff";
    }
    "plain"
}

pub fn display_name(language: &str) -> &'static str {
    LANGUAGES.iter().find(|(id, _)| *id == language).map_or("Plain text", |(_, name)| name)
}

/// (id, name) in the order of the status-bar picker.
pub fn language_list() -> &'static [(&'static str, &'static str)] {
    LANGUAGES
}

/// "# ", "// ", "-- ", or "" when the language has no line comment.
pub fn line_comment(language: &str) -> &'static str {
    match language {
        "python" | "shell" | "makefile" | "dockerfile" | "yaml" | "toml" | "ruby" => "# ",
        "javascript" | "typescript" | "c" | "cpp" | "csharp" | "java" | "kotlin" | "go" | "rust" | "swift" | "php"
        | "qml" | "json" | "css" => "// ",
        "lua" | "sql" => "-- ",
        _ => "",
    }
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn run(lang: &str, lines: &[&str]) -> Vec<Vec<(String, Kind)>> {
        let h = Highlighter::new(lang);
        let mut state = 0;
        let mut out = Vec::new();
        let mut result = Vec::new();
        for l in lines {
            state = h.highlight_line(l, state, &mut out);
            result.push(out.iter().map(|(r, k)| (l[r.clone()].to_string(), *k)).collect());
        }
        result
    }

    fn has(spans: &[(String, Kind)], text: &str, kind: Kind) -> bool {
        spans.iter().any(|(t, k)| t == text && *k == kind)
    }

    #[test]
    fn detects_languages() {
        assert_eq!(language_for("main.rs", ""), "rust");
        assert_eq!(language_for("/home/x/Notes.MD", ""), "markdown");
        assert_eq!(language_for("Makefile", ""), "makefile");
        assert_eq!(language_for("Dockerfile.dev", ""), "dockerfile");
        assert_eq!(language_for("foo.h", ""), "cpp");
        assert_eq!(language_for("a.yml", ""), "yaml");
        assert_eq!(language_for(".bashrc", ""), "shell");
        assert_eq!(language_for("deploy", "#!/bin/bash"), "shell");
        assert_eq!(language_for("tool", "#!/usr/bin/env python3"), "python");
        assert_eq!(language_for("page", "<!doctype html>"), "html");
        assert_eq!(language_for("x.unknown", "hello"), "plain");
        assert_eq!(display_name("cpp"), "C++");
        assert_eq!(display_name("nope"), "Plain text");
        assert_eq!(language_list().len(), 27);
        assert_eq!(line_comment("lua"), "-- ");
        assert_eq!(line_comment("markdown"), "");
    }

    #[test]
    fn python_line() {
        let r = run("python", &["if x == \"a\\n\": # note"]);
        let s = &r[0];
        assert!(has(s, "if", Kind::Keyword));
        assert!(has(s, "\"a\\n\"", Kind::String) || has(s, "\"a", Kind::String));
        assert!(has(s, "\\n", Kind::Escape));
        assert!(has(s, "# note", Kind::Comment));
        assert!(has(s, "==", Kind::Operator));
    }

    #[test]
    fn python_triple_quotes_carry() {
        let r = run("python", &["x = \"\"\"abc", "still", "end\"\"\" + 1"]);
        assert!(has(&r[0], "\"\"\"abc", Kind::String));
        assert!(has(&r[1], "still", Kind::String));
        assert!(has(&r[2], "end\"\"\"", Kind::String));
        assert!(has(&r[2], "1", Kind::Number));
    }

    #[test]
    fn c_block_comment_two_lines() {
        let h = Highlighter::new("c");
        let mut out = Vec::new();
        let s1 = h.highlight_line("int a; /* start", 0, &mut out);
        assert_eq!(s1, IN_BLOCK_COMMENT);
        assert_eq!(out.last().unwrap().1, Kind::Comment);
        let s2 = h.highlight_line("end */ return 0;", s1, &mut out);
        assert_eq!(s2, 0);
        assert_eq!(out[0], (0..6, Kind::Comment));
        assert!(out.iter().any(|(r, k)| &"end */ return 0;"[r.clone()] == "return" && *k == Kind::Keyword));
    }

    #[test]
    fn markdown_heading_and_code() {
        let r = run("markdown", &["# Title", "Some `code` and **bold** text", "```", "# not heading", "```"]);
        assert_eq!(r[0], vec![("# Title".to_string(), Kind::Heading1)]);
        assert!(has(&r[1], "`code`", Kind::Code));
        assert!(has(&r[1], "**bold**", Kind::Bold));
        assert_eq!(r[3], vec![("# not heading".to_string(), Kind::Code)]);
        let h = Highlighter::new("markdown");
        let mut out = Vec::new();
        assert_eq!(h.highlight_line("```", 0, &mut out), IN_FENCE_BACKTICK);
        assert_eq!(h.highlight_line("```", IN_FENCE_BACKTICK, &mut out), 0);
    }

    #[test]
    fn markdown_list_and_link() {
        let r = run("markdown", &["- [x] done [site](http://a.b)"]);
        assert!(has(&r[0], "-", Kind::ListMarker));
        assert!(has(&r[0], "[x] ", Kind::Keyword));
        assert!(has(&r[0], "site", Kind::Link));
    }

    #[test]
    fn diff_lines() {
        let r = run("diff", &["--- a/x", "@@ -1 +1 @@", "+new", "-old", " ctx"]);
        assert_eq!(r[0][0].1, Kind::Bold);
        assert_eq!(r[1][0].1, Kind::Decorator);
        assert_eq!(r[2][0].1, Kind::Added);
        assert_eq!(r[3][0].1, Kind::Removed);
        assert!(r[4].is_empty());
    }

    #[test]
    fn yaml_ini_markup() {
        let r = run("yaml", &["name: \"x # y\" # c", "- port: 80"]);
        assert!(has(&r[0], "name", Kind::Property));
        assert!(has(&r[0], "\"x # y\"", Kind::String));
        // Like the C++: the first "#" is inside the string, so the line has no comment at all.
        assert!(!r[0].iter().any(|(_, k)| *k == Kind::Comment));
        assert!(has(&r[1], "80", Kind::Number));
        let r = run("yaml", &["key: val # c"]);
        assert!(has(&r[0], "# c", Kind::Comment));
        let r = run("toml", &["[core]", "a = true # c", "n = 5"]);
        assert_eq!(r[0][0].1, Kind::Section);
        assert!(has(&r[1], "true", Kind::Constant));
        assert!(has(&r[1], " # c", Kind::Comment));
        assert!(has(&r[2], "5", Kind::Number));
        let r = run("html", &["<a href=\"x\">&amp;</a><!-- c", "d --> e"]);
        assert!(has(&r[0], "<a", Kind::Tag));
        assert!(has(&r[0], "href", Kind::Attribute));
        assert!(has(&r[0], "&amp;", Kind::Escape));
        assert!(has(&r[1], "d -->", Kind::Comment));
    }

    #[test]
    fn non_ascii_does_not_panic() {
        for lang in ["python", "markdown", "yaml", "toml", "html", "css", "sql", "shell", "json"] {
            let _ = run(lang, &["é = \"ü\\é\" # ñ `ö` **ä** [ü](é) $é", "  = ü: 3é", "- ü: “x”"]);
        }
    }

    #[test]
    fn styles() {
        let theme = Theme::default();
        let s = style_of(Kind::Keyword, &theme, true);
        assert!(s.bold);
        assert_eq!(s.color, egui::Color32::from_rgb(0xc6, 0x78, 0xdd));
        assert!(style_of(Kind::Code, &theme, false).background.is_some());
    }
}
