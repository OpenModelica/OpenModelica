/*
 * This file is part of OpenModelica.
 *
 * Copyright (c) 1998-2026, Open Source Modelica Consortium (OSMC),
 * c/o Linköpings universitet, Department of Computer and Information Science,
 * SE-58183 Linköping, Sweden.
 *
 * All rights reserved.
 *
 * THIS PROGRAM IS PROVIDED UNDER THE TERMS OF AGPL VERSION 3 LICENSE OR
 * THIS OSMC PUBLIC LICENSE (OSMC-PL) VERSION 1.8.
 * ANY USE, REPRODUCTION OR DISTRIBUTION OF THIS PROGRAM CONSTITUTES
 * RECIPIENT'S ACCEPTANCE OF THE OSMC PUBLIC LICENSE OR THE GNU AGPL
 * VERSION 3, ACCORDING TO RECIPIENTS CHOICE.
 *
 * The OpenModelica software and the OSMC (Open Source Modelica Consortium)
 * Public License (OSMC-PL) are obtained from OSMC, either from the above
 * address, from the URLs:
 * http://www.openmodelica.org or
 * https://github.com/OpenModelica/ or
 * http://www.ida.liu.se/projects/OpenModelica,
 * and in the OpenModelica distribution.
 *
 * GNU AGPL version 3 is obtained from:
 * https://www.gnu.org/licenses/licenses.html#GPL
 *
 * This program is distributed WITHOUT ANY WARRANTY; without
 * even the implied warranty of MERCHANTABILITY or FITNESS
 * FOR A PARTICULAR PURPOSE, EXCEPT AS EXPRESSLY SET FORTH
 * IN THE BY RECIPIENT SELECTED SUBSIDIARY LICENSE CONDITIONS OF OSMC-PL.
 *
 * See the full OSMC Public License conditions for more details.
 *
 */

//! Lexer for Modelica / MetaModelica source files.
//!
//! Call [`lex`] to obtain a flat `Vec<Token>` from a source string.
//! Whitespace and comments are discarded. All keyword discrimination is
//! grammar-dependent; see [`Grammar`].

use super::Grammar;
use arcstr::{ArcStr, literal};

/// A single token with its start position in the source file.
/// Line and column are both 1-based.
#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub line: u32,
    pub col: u32,
}

/// A line (`//…`) or block (`/*…*/`) comment captured by the lexer.
///
/// Unlike `Token`, comments are not passed to the grammar parser. Instead they
/// are kept in a parallel stream and inserted into the AST at "checkpoint"
/// points where the parser is past any backtracking — mirroring the ANTLR3
/// `HIDDEN` channel approach used by `Modelica.g`.
///
/// `text` is the *raw* comment, including the leading `//` or `/* */`
/// delimiters, so the code generator can re-emit it verbatim.
#[derive(Debug, Clone, PartialEq)]
pub struct CommentToken {
    pub kind: CommentKind,
    pub line: u32,
    pub col: u32,
    pub end_line: u32,
    pub end_col: u32,
    pub text: arcstr::ArcStr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommentKind {
    /// `// …` — terminated by newline or EOF, never crosses lines.
    Line,
    /// `/* … */` — may span multiple lines.
    Block,
}

/// All possible token kinds produced by the lexer.
#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    // -----------------------------------------------------------------------
    // Literals
    // -----------------------------------------------------------------------
    /// Identifier or quoted identifier (content between single quotes).
    Ident(ArcStr),
    /// Integer literal, stored as i32.
    Int(i32),
    /// Real literal, stored as f64 and original string.
    Real(f64, ArcStr),
    /// String literal: raw content between the double-quote delimiters.
    /// Escape sequences are preserved as written (e.g. `\n` stays `\n`).
    Str(ArcStr),

    // -----------------------------------------------------------------------
    // Base Modelica keywords (all grammars)
    // -----------------------------------------------------------------------
    Algorithm,
    And,
    Annotation,
    Block,
    Break,
    Class,
    Connect,
    Connector,
    Constant,
    Constrainedby,
    Der,
    Discrete,
    Each,
    Else,
    Elseif,
    Elsewhen,
    Encapsulated,
    End,
    Enumeration,
    Equation,
    Expandable,
    Extends,
    External,
    False,
    Final,
    Flow,
    For,
    Function,
    If,
    Import,
    In,
    Initial,
    Inner,
    Input,
    Loop,
    Model,
    Not,
    Operator,
    Or,
    Outer,
    Output,
    Overload,
    Package,
    Parameter,
    Partial,
    Protected,
    Public,
    Record,
    Redeclare,
    Replaceable,
    Return,
    Then,
    True,
    Type,
    When,
    While,
    Within,

    // -----------------------------------------------------------------------
    // MetaModelica keywords (Grammar::MetaModelica only)
    // -----------------------------------------------------------------------
    As,
    Case,
    Continue,
    Failure,
    Guard,
    Local,
    Match,
    Matchcontinue,
    Subtypeof,
    Threaded,
    Try,
    Uniontype,
    Wild,    // `_`  — standalone wildcard
    Allwild, // `__` — double wildcard

    // ParModelica extensions (Grammar::MetaModelica only)
    Parfor,
    Parallel,
    Parlocal,
    Parglobal,
    Parkernel,

    // -----------------------------------------------------------------------
    // Grammar-version-gated keywords
    // -----------------------------------------------------------------------
    /// `stream` — Modelica 3.1+, always a keyword in MetaModelica.
    Stream,
    /// `pure` — Modelica 3.3+, always a keyword in MetaModelica.
    Pure,
    /// `impure` — Modelica 3.3+, always a keyword in MetaModelica.
    Impure,
    /// `time` — Modelica 3.7+ under `--strict`; otherwise an identifier.
    Time,
    /// `optimization` — Optimica extension; treated as identifier in Modelica2.
    Optimization,
    /// `constraint` — Optimica extension; treated as identifier in Modelica2.
    Constraint,
    /// `field` — PDEModelica type prefix; identifier in other grammars.
    Field,
    /// `nonfield` — PDEModelica type prefix; identifier in other grammars.
    Nonfield,
    /// `indomain` — PDEModelica equation-domain suffix; identifier otherwise.
    Indomain,

    // -----------------------------------------------------------------------
    // OpenModelica dollar-prefixed extensions
    // -----------------------------------------------------------------------
    Code,           // $Code
    CodeName,       // $TypeName
    CodeExp,        // $Expression
    CodeVar,        // $Var
    CodeAnnotation, // $annotation

    // -----------------------------------------------------------------------
    // Operators — arithmetic
    // -----------------------------------------------------------------------
    Plus,
    Minus,
    Star,
    Slash,
    Power,
    Percent,
    /// `.+` element-wise plus
    PlusEw,
    /// `.-` element-wise minus
    MinusEw,
    /// `.*` element-wise multiply
    StarEw,
    /// `./` element-wise divide
    SlashEw,
    /// `.^` element-wise power
    PowerEw,

    // -----------------------------------------------------------------------
    // Operators — comparison
    // -----------------------------------------------------------------------
    Less,
    Leq,
    Greater,
    Geq,
    /// `==`
    EqEq,
    /// `<>`
    NotEq,

    // -----------------------------------------------------------------------
    // Operators — punctuation
    // -----------------------------------------------------------------------
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    /// `=`
    Equal,
    /// `:=`
    Assign,
    Comma,
    Colon,
    /// `::`
    ColonColon,
    Semi,
    Dot,
    Pipe,

    // -----------------------------------------------------------------------
    // Special
    // -----------------------------------------------------------------------
    /// UTF-8 byte-order mark (U+FEFF).
    BOM,
}

// ---------------------------------------------------------------------------
// Token end-position helpers
// ---------------------------------------------------------------------------

impl TokenKind {
    /// Number of source characters spanned by this token kind.
    ///
    /// Limitations:
    /// - `Ident` produced from a quoted identifier (`'...'`) is
    ///   indistinguishable from a plain one; returns content length, not `+2`.
    /// - `And` from `&&` and `Not` from `!` return the keyword spelling length
    ///   (`"and"` = 3, `"not"` = 3) rather than 2 or 1.
    pub fn source_char_len(&self) -> u32 {
        match self {
            TokenKind::Ident(s) => s.chars().count() as u32,
            TokenKind::Int(n) => n.to_string().len() as u32,
            TokenKind::Real(_, s) => s.chars().count() as u32,
            // Content has escape sequences preserved (e.g. `\n` → `\` + `n`,
            // 2 chars in both raw string and source), so char count + 2 quotes
            // gives the correct source length for single-line strings.
            TokenKind::Str(s) => s.chars().count() as u32 + 2,

            TokenKind::Wild => 1,     // `_`
            TokenKind::Allwild => 2,  // `__`
            TokenKind::Operator => 8, // "operator" (absent from keyword_as_str)

            // Single-char punctuation / operators
            TokenKind::Plus
            | TokenKind::Minus
            | TokenKind::Star
            | TokenKind::Slash
            | TokenKind::Power
            | TokenKind::Percent
            | TokenKind::Less
            | TokenKind::Greater
            | TokenKind::LParen
            | TokenKind::RParen
            | TokenKind::LBracket
            | TokenKind::RBracket
            | TokenKind::LBrace
            | TokenKind::RBrace
            | TokenKind::Equal
            | TokenKind::Comma
            | TokenKind::Colon
            | TokenKind::Semi
            | TokenKind::Dot
            | TokenKind::Pipe
            | TokenKind::BOM => 1,

            // Two-char operators
            TokenKind::EqEq
            | TokenKind::NotEq
            | TokenKind::Leq
            | TokenKind::Geq
            | TokenKind::Assign
            | TokenKind::ColonColon
            | TokenKind::PlusEw
            | TokenKind::MinusEw
            | TokenKind::StarEw
            | TokenKind::SlashEw
            | TokenKind::PowerEw => 2,

            // $-prefixed OpenModelica extensions
            TokenKind::Code => 5,            // "$Code"
            TokenKind::CodeName => 9,        // "$TypeName"
            TokenKind::CodeExp => 11,        // "$Expression"
            TokenKind::CodeVar => 4,         // "$Var"
            TokenKind::CodeAnnotation => 11, // "$annotation"
            TokenKind::Overload => 9,        // "$overload"

            // All remaining variants are keywords covered by keyword_as_str.
            // All keywords are ASCII so .len() == char count.
            _ => keyword_as_str(self).unwrap().len() as u32,
        }
    }
}

impl Token {
    /// Compute the 1-based `(end_line, end_col)` of the last character of this token.
    ///
    /// String literals may contain embedded newlines; those are scanned to
    /// determine the correct end position.  All other tokens are assumed
    /// single-line and end at `(line, col + source_char_len - 1)`.
    pub fn end_pos(&self) -> (u32, u32) {
        if let TokenKind::Str(s) = &self.kind {
            let mut line = self.line;
            let mut col = self.col + 1; // step past opening `"`
            for ch in s.chars() {
                if ch == '\n' {
                    line += 1;
                    col = 1;
                } else {
                    col += 1;
                }
            }
            return (line, col); // col is now on the closing `"`
        }
        (self.line, self.col + self.kind.source_char_len() - 1)
    }
}

// ---------------------------------------------------------------------------
// Keyword-to-string helper
// ---------------------------------------------------------------------------

/// If `kind` is a keyword, return its source spelling; otherwise return `None`.
pub fn keyword_as_str(kind: &TokenKind) -> Option<&'static str> {
    match kind {
        TokenKind::Algorithm => Some("algorithm"),
        TokenKind::And => Some("and"),
        TokenKind::Annotation => Some("annotation"),
        TokenKind::Block => Some("block"),
        TokenKind::Break => Some("break"),
        TokenKind::Class => Some("class"),
        TokenKind::Connect => Some("connect"),
        TokenKind::Connector => Some("connector"),
        TokenKind::Constant => Some("constant"),
        TokenKind::Constrainedby => Some("constrainedby"),
        TokenKind::Der => Some("der"),
        TokenKind::Discrete => Some("discrete"),
        TokenKind::Each => Some("each"),
        TokenKind::Else => Some("else"),
        TokenKind::Elseif => Some("elseif"),
        TokenKind::Elsewhen => Some("elsewhen"),
        TokenKind::Encapsulated => Some("encapsulated"),
        TokenKind::End => Some("end"),
        TokenKind::Enumeration => Some("enumeration"),
        TokenKind::Equation => Some("equation"),
        TokenKind::Expandable => Some("expandable"),
        TokenKind::Extends => Some("extends"),
        TokenKind::External => Some("external"),
        TokenKind::False => Some("false"),
        TokenKind::Final => Some("final"),
        TokenKind::Flow => Some("flow"),
        TokenKind::For => Some("for"),
        TokenKind::Function => Some("function"),
        TokenKind::If => Some("if"),
        TokenKind::Import => Some("import"),
        TokenKind::In => Some("in"),
        TokenKind::Initial => Some("initial"),
        TokenKind::Inner => Some("inner"),
        TokenKind::Input => Some("input"),
        TokenKind::Loop => Some("loop"),
        TokenKind::Model => Some("model"),
        TokenKind::Not => Some("not"),
        TokenKind::Operator => Some("operator"),
        TokenKind::Or => Some("or"),
        TokenKind::Outer => Some("outer"),
        TokenKind::Output => Some("output"),
        TokenKind::Overload => Some("$overload"),
        TokenKind::Package => Some("package"),
        TokenKind::Parameter => Some("parameter"),
        TokenKind::Partial => Some("partial"),
        TokenKind::Protected => Some("protected"),
        TokenKind::Public => Some("public"),
        TokenKind::Record => Some("record"),
        TokenKind::Redeclare => Some("redeclare"),
        TokenKind::Replaceable => Some("replaceable"),
        TokenKind::Return => Some("return"),
        TokenKind::Then => Some("then"),
        TokenKind::True => Some("true"),
        TokenKind::Type => Some("type"),
        TokenKind::When => Some("when"),
        TokenKind::While => Some("while"),
        TokenKind::Within => Some("within"),
        TokenKind::As => Some("as"),
        TokenKind::Case => Some("case"),
        TokenKind::Continue => Some("continue"),
        TokenKind::Failure => Some("failure"),
        TokenKind::Guard => Some("guard"),
        TokenKind::Local => Some("local"),
        TokenKind::Match => Some("match"),
        TokenKind::Matchcontinue => Some("matchcontinue"),
        TokenKind::Subtypeof => Some("subtypeof"),
        TokenKind::Threaded => Some("threaded"),
        TokenKind::Try => Some("try"),
        TokenKind::Uniontype => Some("uniontype"),
        TokenKind::Parfor => Some("parfor"),
        TokenKind::Parallel => Some("parallel"),
        TokenKind::Parlocal => Some("parlocal"),
        TokenKind::Parglobal => Some("parglobal"),
        TokenKind::Parkernel => Some("parkernel"),
        TokenKind::Stream => Some("stream"),
        TokenKind::Pure => Some("pure"),
        TokenKind::Impure => Some("impure"),
        TokenKind::Time => Some("time"),
        TokenKind::Optimization => Some("optimization"),
        TokenKind::Constraint => Some("constraint"),
        TokenKind::Field => Some("field"),
        TokenKind::Nonfield => Some("nonfield"),
        TokenKind::Indomain => Some("indomain"),
        _ => None,
    }
}

/// Source spelling of a token, for syntax diagnostics like
/// `"No viable alternative near token: %s"` (the C parser uses the ANTLR
/// token text here, see `Parser/parse.c` `displayRecognitionError`).
///
/// Quoted identifiers lose their quotes (the lexer strips them), matching
/// the limitation documented on [`TokenKind::source_char_len`].
pub fn source_text(kind: &TokenKind) -> String {
    match kind {
        TokenKind::Ident(s) => s.to_string(),
        TokenKind::Int(n) => n.to_string(),
        TokenKind::Real(_, s) => s.to_string(),
        TokenKind::Str(s) => format!("\"{s}\""),

        TokenKind::Wild => "_".to_owned(),
        TokenKind::Allwild => "__".to_owned(),

        TokenKind::Plus => "+".to_owned(),
        TokenKind::Minus => "-".to_owned(),
        TokenKind::Star => "*".to_owned(),
        TokenKind::Slash => "/".to_owned(),
        TokenKind::Power => "^".to_owned(),
        TokenKind::Percent => "%".to_owned(),
        TokenKind::PlusEw => ".+".to_owned(),
        TokenKind::MinusEw => ".-".to_owned(),
        TokenKind::StarEw => ".*".to_owned(),
        TokenKind::SlashEw => "./".to_owned(),
        TokenKind::PowerEw => ".^".to_owned(),

        TokenKind::Less => "<".to_owned(),
        TokenKind::Leq => "<=".to_owned(),
        TokenKind::Greater => ">".to_owned(),
        TokenKind::Geq => ">=".to_owned(),
        TokenKind::EqEq => "==".to_owned(),
        TokenKind::NotEq => "<>".to_owned(),

        TokenKind::LParen => "(".to_owned(),
        TokenKind::RParen => ")".to_owned(),
        TokenKind::LBracket => "[".to_owned(),
        TokenKind::RBracket => "]".to_owned(),
        TokenKind::LBrace => "{".to_owned(),
        TokenKind::RBrace => "}".to_owned(),
        TokenKind::Equal => "=".to_owned(),
        TokenKind::Assign => ":=".to_owned(),
        TokenKind::Comma => ",".to_owned(),
        TokenKind::Colon => ":".to_owned(),
        TokenKind::ColonColon => "::".to_owned(),
        TokenKind::Semi => ";".to_owned(),
        TokenKind::Dot => ".".to_owned(),
        TokenKind::Pipe => "|".to_owned(),

        TokenKind::Code => "$Code".to_owned(),
        TokenKind::CodeName => "$TypeName".to_owned(),
        TokenKind::CodeExp => "$Expression".to_owned(),
        TokenKind::CodeVar => "$Var".to_owned(),
        TokenKind::CodeAnnotation => "$annotation".to_owned(),

        TokenKind::BOM => "\u{FEFF}".to_owned(),

        // All remaining variants are keywords covered by keyword_as_str.
        other => keyword_as_str(other)
            .expect("token kind has neither dedicated spelling nor keyword text")
            .to_owned(),
    }
}

/// The keywords of every grammar, then identifiers that share a static string.
const WORDS: [&str; 230] = [
    "_",
    "__",
    "algorithm",
    "and",
    "annotation",
    "as",
    "block",
    "break",
    "case",
    "class",
    "connect",
    "connector",
    "constant",
    "constrainedby",
    "constraint",
    "continue",
    "der",
    "discrete",
    "each",
    "else",
    "elseif",
    "elsewhen",
    "encapsulated",
    "end",
    "enumeration",
    "equation",
    "expandable",
    "extends",
    "external",
    "failure",
    "false",
    "field",
    "final",
    "flow",
    "for",
    "function",
    "guard",
    "if",
    "import",
    "impure",
    "in",
    "indomain",
    "initial",
    "inner",
    "input",
    "local",
    "loop",
    "match",
    "matchcontinue",
    "model",
    "nonfield",
    "not",
    "operator",
    "optimization",
    "or",
    "outer",
    "output",
    "package",
    "parallel",
    "parameter",
    "parfor",
    "parglobal",
    "parkernel",
    "parlocal",
    "partial",
    "protected",
    "public",
    "pure",
    "record",
    "redeclare",
    "replaceable",
    "return",
    "stream",
    "subtypeof",
    "then",
    "threaded",
    "true",
    "try",
    "type",
    "uniontype",
    "when",
    "while",
    "within",
    "extent",
    "points",
    "Line",
    "color",
    "Placement",
    "transformation",
    "origin",
    "rotation",
    "thickness",
    "pattern",
    "smooth",
    "Rectangle",
    "Polygon",
    "Ellipse",
    "Text",
    "Bitmap",
    "textString",
    "textColor",
    "fontSize",
    "fontName",
    "horizontalAlignment",
    "fillColor",
    "fillPattern",
    "lineColor",
    "lineThickness",
    "LinePattern",
    "FillPattern",
    "Smooth",
    "Solid",
    "None",
    "Dash",
    "Arrow",
    "arrow",
    "arrowSize",
    "Icon",
    "Diagram",
    "coordinateSystem",
    "preserveAspectRatio",
    "initialScale",
    "graphics",
    "iconTransformation",
    "visible",
    "radius",
    "cornerRadius",
    "startAngle",
    "endAngle",
    "closure",
    "Documentation",
    "info",
    "revisions",
    "Dialog",
    "tab",
    "group",
    "enable",
    "showStartAttribute",
    "choices",
    "choicesAllMatching",
    "defaultComponentName",
    "defaultComponentPrefixes",
    "experiment",
    "StartTime",
    "StopTime",
    "Tolerance",
    "Interval",
    "Evaluate",
    "HideResult",
    "Inline",
    "derivative",
    "inverse",
    "version",
    "uses",
    "missingInnerMessage",
    "unassignedMessage",
    "Real",
    "Integer",
    "Boolean",
    "String",
    "unit",
    "displayUnit",
    "quantity",
    "min",
    "max",
    "start",
    "fixed",
    "nominal",
    "stateSelect",
    "Modelica",
    "SI",
    "Units",
    "NonSI",
    "Blocks",
    "Interfaces",
    "Icons",
    "Fluid",
    "Media",
    "Medium",
    "Thermal",
    "Electrical",
    "Mechanics",
    "Math",
    "Constants",
    "Types",
    "Utilities",
    "BaseClasses",
    "Examples",
    "Sources",
    "Sensors",
    "Components",
    "Basic",
    "Analog",
    "RealInput",
    "RealOutput",
    "BooleanInput",
    "BooleanOutput",
    "IntegerInput",
    "IntegerOutput",
    "HeatTransfer",
    "Temperature",
    "Pressure",
    "MassFlowRate",
    "Time",
    "port_a",
    "port_b",
    "ports",
    "m_flow",
    "m_flow_nominal",
    "nPorts",
    "u",
    "u1",
    "u2",
    "y",
    "k",
    "x",
    "v",
    "p",
    "n",
    "T",
    "m",
    "h",
    "R",
    "f",
    "a",
    "i",
    "e",
    "Q_flow",
    "pi",
    "time",
];
const N_KEYWORDS: usize = 83;
static COMMON_IDENTS: [ArcStr; 147] = [
    literal!("extent"),
    literal!("points"),
    literal!("Line"),
    literal!("color"),
    literal!("Placement"),
    literal!("transformation"),
    literal!("origin"),
    literal!("rotation"),
    literal!("thickness"),
    literal!("pattern"),
    literal!("smooth"),
    literal!("Rectangle"),
    literal!("Polygon"),
    literal!("Ellipse"),
    literal!("Text"),
    literal!("Bitmap"),
    literal!("textString"),
    literal!("textColor"),
    literal!("fontSize"),
    literal!("fontName"),
    literal!("horizontalAlignment"),
    literal!("fillColor"),
    literal!("fillPattern"),
    literal!("lineColor"),
    literal!("lineThickness"),
    literal!("LinePattern"),
    literal!("FillPattern"),
    literal!("Smooth"),
    literal!("Solid"),
    literal!("None"),
    literal!("Dash"),
    literal!("Arrow"),
    literal!("arrow"),
    literal!("arrowSize"),
    literal!("Icon"),
    literal!("Diagram"),
    literal!("coordinateSystem"),
    literal!("preserveAspectRatio"),
    literal!("initialScale"),
    literal!("graphics"),
    literal!("iconTransformation"),
    literal!("visible"),
    literal!("radius"),
    literal!("cornerRadius"),
    literal!("startAngle"),
    literal!("endAngle"),
    literal!("closure"),
    literal!("Documentation"),
    literal!("info"),
    literal!("revisions"),
    literal!("Dialog"),
    literal!("tab"),
    literal!("group"),
    literal!("enable"),
    literal!("showStartAttribute"),
    literal!("choices"),
    literal!("choicesAllMatching"),
    literal!("defaultComponentName"),
    literal!("defaultComponentPrefixes"),
    literal!("experiment"),
    literal!("StartTime"),
    literal!("StopTime"),
    literal!("Tolerance"),
    literal!("Interval"),
    literal!("Evaluate"),
    literal!("HideResult"),
    literal!("Inline"),
    literal!("derivative"),
    literal!("inverse"),
    literal!("version"),
    literal!("uses"),
    literal!("missingInnerMessage"),
    literal!("unassignedMessage"),
    literal!("Real"),
    literal!("Integer"),
    literal!("Boolean"),
    literal!("String"),
    literal!("unit"),
    literal!("displayUnit"),
    literal!("quantity"),
    literal!("min"),
    literal!("max"),
    literal!("start"),
    literal!("fixed"),
    literal!("nominal"),
    literal!("stateSelect"),
    literal!("Modelica"),
    literal!("SI"),
    literal!("Units"),
    literal!("NonSI"),
    literal!("Blocks"),
    literal!("Interfaces"),
    literal!("Icons"),
    literal!("Fluid"),
    literal!("Media"),
    literal!("Medium"),
    literal!("Thermal"),
    literal!("Electrical"),
    literal!("Mechanics"),
    literal!("Math"),
    literal!("Constants"),
    literal!("Types"),
    literal!("Utilities"),
    literal!("BaseClasses"),
    literal!("Examples"),
    literal!("Sources"),
    literal!("Sensors"),
    literal!("Components"),
    literal!("Basic"),
    literal!("Analog"),
    literal!("RealInput"),
    literal!("RealOutput"),
    literal!("BooleanInput"),
    literal!("BooleanOutput"),
    literal!("IntegerInput"),
    literal!("IntegerOutput"),
    literal!("HeatTransfer"),
    literal!("Temperature"),
    literal!("Pressure"),
    literal!("MassFlowRate"),
    literal!("Time"),
    literal!("port_a"),
    literal!("port_b"),
    literal!("ports"),
    literal!("m_flow"),
    literal!("m_flow_nominal"),
    literal!("nPorts"),
    literal!("u"),
    literal!("u1"),
    literal!("u2"),
    literal!("y"),
    literal!("k"),
    literal!("x"),
    literal!("v"),
    literal!("p"),
    literal!("n"),
    literal!("T"),
    literal!("m"),
    literal!("h"),
    literal!("R"),
    literal!("f"),
    literal!("a"),
    literal!("i"),
    literal!("e"),
    literal!("Q_flow"),
    literal!("pi"),
    literal!("time"),
];

const WORD_SLOT_BITS: u32 = 10;

const fn word_hash(w: &[u8]) -> usize {
    let mut h: u32 = 0x811c9dc5;
    let mut i = 0;
    while i < w.len() {
        h = (h ^ w[i] as u32).wrapping_mul(0x01000193);
        i += 1;
    }
    (h >> (32 - WORD_SLOT_BITS)) as usize
}

/// Open-addressing index into [`WORDS`] (`0` = empty, otherwise index + 1).
static WORD_SLOTS: [u16; 1 << WORD_SLOT_BITS] = {
    let mut slots = [0u16; 1 << WORD_SLOT_BITS];
    let mut i = 0;
    while i < WORDS.len() {
        let mut j = word_hash(WORDS[i].as_bytes());
        while slots[j] != 0 {
            j = (j + 1) & ((1 << WORD_SLOT_BITS) - 1);
        }
        slots[j] = i as u16 + 1;
        i += 1;
    }
    slots
};

enum Word {
    Keyword,
    Common(&'static ArcStr),
    Other,
}

#[inline]
fn lookup_word(word: &str) -> Word {
    let mut j = word_hash(word.as_bytes());
    loop {
        match WORD_SLOTS[j] {
            0 => return Word::Other,
            k => {
                let k = k as usize - 1;
                if WORDS[k] == word {
                    return if k < N_KEYWORDS {
                        Word::Keyword
                    } else {
                        Word::Common(&COMMON_IDENTS[k - N_KEYWORDS])
                    };
                }
            }
        }
        j = (j + 1) & ((1 << WORD_SLOT_BITS) - 1);
    }
}

// ---------------------------------------------------------------------------
// Error type
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct LexError {
    pub line: u32,
    pub col: u32,
    pub message: String,
}

impl std::fmt::Display for LexError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "lex error at {}:{}: {}", self.line, self.col, self.message)
    }
}

impl std::error::Error for LexError {}

// ---------------------------------------------------------------------------
// Lexer internals
// ---------------------------------------------------------------------------

struct Lexer<'s> {
    src: &'s str,
    /// Byte offset of the next character to read.
    pos: usize,
    line: u32,
    col: u32,
    grammar: &'s Grammar,
    /// Parallel stream of `//` and `/*` comments encountered between tokens.
    /// Only populated when [`lex_with_comments`] is used; otherwise the lexer
    /// is configured to discard them via `record_comments == false`.
    comments: Vec<CommentToken>,
    record_comments: bool,
}

impl<'s> Lexer<'s> {
    fn new(src: &'s str, grammar: &'s Grammar) -> Self {
        Lexer {
            src,
            pos: 0,
            line: 1,
            col: 1,
            grammar,
            comments: Vec::new(),
            record_comments: false,
        }
    }

    #[inline]
    fn peek(&self) -> Option<char> {
        match self.src.as_bytes().get(self.pos) {
            Some(&b) if b < 0x80 => Some(b as char),
            Some(_) => self.src[self.pos..].chars().next(),
            None => None,
        }
    }

    #[inline]
    fn peek_byte(&self) -> Option<u8> {
        self.src.as_bytes().get(self.pos).copied()
    }

    /// Returns the character *after* the next one without consuming either.
    fn peek2(&self) -> Option<char> {
        let mut it = self.src[self.pos..].chars();
        it.next()?;
        it.next()
    }

    #[inline]
    fn advance(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        if c == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(c)
    }

    fn err(&self, msg: impl Into<String>) -> LexError {
        LexError {
            line: self.line,
            col: self.col,
            message: msg.into(),
        }
    }

    /// Advance over `src[pos..end]`, which contains no newline.
    fn skip_to_on_line(&mut self, end: usize) {
        let chars = self.src.as_bytes()[self.pos..end]
            .iter()
            .filter(|&&b| b & 0xC0 != 0x80)
            .count();
        self.col += chars as u32;
        self.pos = end;
    }

    fn skip_whitespace_and_comments(&mut self) -> Result<(), LexError> {
        let bytes = self.src.as_bytes();
        loop {
            match self.peek_byte() {
                Some(b' ' | b'\t' | b'\r') => {
                    self.pos += 1;
                    self.col += 1;
                }
                Some(b'\n') => {
                    self.pos += 1;
                    self.line += 1;
                    self.col = 1;
                }
                Some(b'/') => match bytes.get(self.pos + 1) {
                    Some(b'/') => {
                        // Line comment. The position recorded is the position
                        // of the leading `/`.
                        let start_line = self.line;
                        let start_col = self.col;
                        let start_pos = self.pos;
                        let end = bytes[self.pos..]
                            .iter()
                            .position(|&b| b == b'\n')
                            .map_or(bytes.len(), |n| self.pos + n);
                        self.skip_to_on_line(end);
                        if self.record_comments {
                            // ANTLR3's `LINE_COMMENT` rule is
                            // `'//' (~('\r'|'\n')*) (NL|EOF)`, so the token text
                            // includes the terminating newline. The Absyn dump
                            // (e.g. `ELEMENTARGCOMMENT`/`EXPRESSIONCOMMENT`)
                            // writes that text verbatim and relies on the
                            // trailing `\n` to put the following element on its
                            // own line — without it a `// foo` comment would
                            // swallow the next token. Include the `\n` (the
                            // loop has already absorbed any preceding `\r`).
                            let text_end = match self.peek() {
                                Some('\n') => self.pos + 1,
                                _ => self.pos, // terminated by EOF
                            };
                            let text: arcstr::ArcStr = self.src[start_pos..text_end].into();
                            // For a single-line comment, end col is one before
                            // current col (current col is on the newline / EOF).
                            self.comments.push(CommentToken {
                                kind: CommentKind::Line,
                                line: start_line,
                                col: start_col,
                                end_line: self.line,
                                end_col: self.col.saturating_sub(1).max(start_col),
                                text,
                            });
                        }
                    }
                    Some(b'*') => {
                        // Block comment.
                        let err_line = self.line;
                        let err_col = self.col;
                        let start_pos = self.pos;
                        self.advance(); // '/'
                        self.advance(); // '*'
                        loop {
                            let Some(n) = bytes[self.pos..].iter().position(|&b| b == b'*' || b == b'\n') else {
                                return Err(LexError {
                                    line: err_line,
                                    col: err_col,
                                    message: "unterminated block comment".into(),
                                });
                            };
                            self.skip_to_on_line(self.pos + n);
                            if bytes[self.pos] == b'\n' {
                                self.pos += 1;
                                self.line += 1;
                                self.col = 1;
                            } else {
                                self.pos += 1;
                                self.col += 1;
                                if bytes.get(self.pos) == Some(&b'/') {
                                    self.pos += 1;
                                    self.col += 1;
                                    break;
                                }
                            }
                        }
                        if self.record_comments {
                            let text: arcstr::ArcStr = self.src[start_pos..self.pos].into();
                            // End position points at the closing '/'.
                            let end_col = self.col.saturating_sub(1).max(1);
                            self.comments.push(CommentToken {
                                kind: CommentKind::Block,
                                line: err_line,
                                col: err_col,
                                end_line: self.line,
                                end_col,
                                text,
                            });
                        }
                    }
                    _ => break,
                },
                _ => break,
            }
        }
        Ok(())
    }

    /// Classify a bare word (already collected) as keyword or identifier,
    /// taking the active grammar into account.
    fn keyword_or_ident(&self, word: &str) -> TokenKind {
        match lookup_word(word) {
            Word::Keyword => {}
            Word::Common(s) => {
                if word == "time"
                    && super::time_is_keyword()
                    && matches!(self.grammar, Grammar::Modelica3 | Grammar::PDEModelica)
                {
                    return TokenKind::Time;
                }
                return TokenKind::Ident(s.clone());
            }
            Word::Other => return TokenKind::Ident(word.into()),
        }

        let meta = matches!(self.grammar, Grammar::MetaModelica);
        // PDEModelica is a Modelica 3 superset, so it gets the Modelica 3
        // keywords (stream/pure/impure) too.
        let m3 = matches!(self.grammar, Grammar::Modelica3 | Grammar::PDEModelica);
        let optimica = matches!(self.grammar, Grammar::Optimica);
        let pde = matches!(self.grammar, Grammar::PDEModelica);

        match word {
            // ---- base keywords ----
            "algorithm" => TokenKind::Algorithm,
            "and" => TokenKind::And,
            "annotation" => TokenKind::Annotation,
            "block" => TokenKind::Block,
            "break" => TokenKind::Break,
            "class" => TokenKind::Class,
            "connect" => TokenKind::Connect,
            "connector" => TokenKind::Connector,
            "constant" => TokenKind::Constant,
            "constrainedby" => TokenKind::Constrainedby,
            // DER/INNER/OUTER live in BaseModelica_Lexer.g: keywords in every
            // grammar. `der` is readmitted as an identifier where Modelica.g's
            // `identifier` rule applies (see `t_ident`), e.g. `function der`
            // in NFModelicaBuiltin.mo; `inner`/`outer` are never identifiers.
            "der" => TokenKind::Der,
            "discrete" => TokenKind::Discrete,
            "each" => TokenKind::Each,
            "else" => TokenKind::Else,
            "elseif" => TokenKind::Elseif,
            "elsewhen" => TokenKind::Elsewhen,
            "encapsulated" => TokenKind::Encapsulated,
            "end" => TokenKind::End,
            "enumeration" => TokenKind::Enumeration,
            "equation" => TokenKind::Equation,
            "expandable" => TokenKind::Expandable,
            "extends" => TokenKind::Extends,
            "external" => TokenKind::External,
            "false" => TokenKind::False,
            "final" => TokenKind::Final,
            "flow" => TokenKind::Flow,
            "for" => TokenKind::For,
            "function" => TokenKind::Function,
            "if" => TokenKind::If,
            "import" => TokenKind::Import,
            "in" => TokenKind::In,
            "initial" => TokenKind::Initial,
            "inner" => TokenKind::Inner,
            "input" => TokenKind::Input,
            "loop" => TokenKind::Loop,
            "model" => TokenKind::Model,
            "not" => TokenKind::Not,
            // OPERATOR lives in BaseModelica_Lexer.g: a keyword in every
            // grammar (the parser re-admits it as an identifier in component
            // references, declarations and named arguments, like Modelica.g).
            "operator" => TokenKind::Operator,
            "or" => TokenKind::Or,
            "outer" => TokenKind::Outer,
            "output" => TokenKind::Output,
            "package" => TokenKind::Package,
            "parameter" => TokenKind::Parameter,
            "partial" => TokenKind::Partial,
            "protected" => TokenKind::Protected,
            "public" => TokenKind::Public,
            "record" => TokenKind::Record,
            "redeclare" => TokenKind::Redeclare,
            "replaceable" => TokenKind::Replaceable,
            "return" => TokenKind::Return,
            "then" => TokenKind::Then,
            "true" => TokenKind::True,
            "type" => TokenKind::Type,
            "when" => TokenKind::When,
            "while" => TokenKind::While,
            "within" => TokenKind::Within,

            // ---- MetaModelica-only keywords ----
            "as" if meta => TokenKind::As,
            #[cfg(feature = "metamodelica_sources")]
            "case" if meta => TokenKind::Case,
            "continue" if meta => TokenKind::Continue,
            #[cfg(feature = "metamodelica_sources")]
            "failure" if meta => TokenKind::Failure,
            "guard" if meta => TokenKind::Guard,
            #[cfg(feature = "metamodelica_sources")]
            "local" if meta => TokenKind::Local,
            #[cfg(feature = "metamodelica_sources")]
            "match" if meta => TokenKind::Match,
            #[cfg(feature = "metamodelica_sources")]
            "matchcontinue" if meta => TokenKind::Matchcontinue,
            "subtypeof" if meta => TokenKind::Subtypeof,
            "threaded" if meta => TokenKind::Threaded,
            "try" if meta => TokenKind::Try,
            "uniontype" if meta => TokenKind::Uniontype,
            // ParModelica (also MetaModelica grammar)
            "parfor" if meta => TokenKind::Parfor,
            "parallel" if meta => TokenKind::Parallel,
            "parlocal" if meta => TokenKind::Parlocal,
            "parglobal" if meta => TokenKind::Parglobal,
            "parkernel" if meta => TokenKind::Parkernel,
            // MetaModelica wildcards (bare _ / __ — with no following ident chars)
            "_" if meta => TokenKind::Wild,
            "__" if meta => TokenKind::Allwild,

            // ---- Modelica 3.x keywords ----
            // (MetaModelica_Lexer.g also declares STREAM.)
            "stream" if m3 || meta => TokenKind::Stream,
            // `pure`/`impure` only became keywords in Modelica 3.3; under
            // `--std=<3.3 --strict` the Modelica-3 lexer demotes them to
            // identifiers (Modelica_3_Lexer.g). The MetaModelica grammar always
            // keeps `impure` a keyword (no such predicate there).
            "pure" if m3 => {
                if super::pure_impure_as_ident() {
                    TokenKind::Ident(word.into())
                } else {
                    TokenKind::Pure
                }
            }
            "impure" if m3 => {
                if super::pure_impure_as_ident() {
                    TokenKind::Ident(word.into())
                } else {
                    TokenKind::Impure
                }
            }
            "impure" if meta => TokenKind::Impure,

            // ---- Optimica extensions (always enabled for now) ----
            "optimization" if optimica => TokenKind::Optimization,
            "constraint" if optimica => TokenKind::Constraint,

            // ---- PDEModelica extensions (BaseModelica_Lexer.g) ----
            "field" if pde => TokenKind::Field,
            "nonfield" if pde => TokenKind::Nonfield,
            "indomain" if pde => TokenKind::Indomain,

            _ => TokenKind::Ident(word.into()),
        }
    }

    /// Lex a string literal; the opening `"` has already been consumed.
    /// The raw content (with escape sequences preserved) is returned.
    fn lex_string(&mut self, start_line: u32, start_col: u32) -> Result<TokenKind, LexError> {
        // Byte offset of the content right after the opening `"`; lines up with
        // the original (pre-sanitization) bytes for the per-literal UTF-8 check.
        let content_start = self.pos;
        let bytes = self.src.as_bytes();
        loop {
            if let Some(n) = bytes[self.pos..]
                .iter()
                .position(|&b| matches!(b, b'"' | b'\\' | b'\n'))
            {
                self.skip_to_on_line(self.pos + n);
            }
            match self.advance() {
                None => return Err(self.err("unterminated string literal")),
                Some('"') => break,
                Some('\\') => match self.advance() {
                    None => return Err(self.err("unterminated escape sequence in string")),
                    Some(c) => self.warn_invalid_escape(c, start_line, start_col),
                },
                Some(_) => {}
            }
        }
        // The closing `"` is one byte, so the content span ends here.
        let content_end = self.pos - 1;
        let raw = &self.src[content_start..content_end];
        match super::convert_string_literal(raw, content_start, content_end) {
            super::StringLiteral::Verbatim => Ok(TokenKind::Str(raw.into())),
            super::StringLiteral::Converted(s) => Ok(TokenKind::Str(s.into())),
            super::StringLiteral::AsciiFallback(ascii) => {
                self.warn_non_utf8(&ascii, start_line, start_col);
                Ok(TokenKind::Str(ascii.into()))
            }
        }
    }

    /// The C `STRING`-rule warning, with the message, truncation (72 chars +
    /// "...") and span (`[start_col, start_col + len]`) of
    /// `BaseModelica_Lexer.g`. `ascii` is the ASCII-fied content, unquoted.
    fn warn_non_utf8(&self, ascii: &str, start_line: u32, start_col: u32) {
        // Every byte is ASCII here, so byte length == display column count.
        let full_len = ascii.len();
        let (mut display, len) = if full_len > 75 {
            (ascii[..72].to_owned(), 72usize)
        } else {
            (ascii.to_owned(), full_len)
        };
        // Keep the printed message on one line (C replaces CR/LF with spaces).
        display = display
            .chars()
            .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
            .collect();
        if full_len > 75 {
            display.push_str("...");
        }
        let encoding = super::source_encoding_label();
        let message = format!(
            "The file was not encoded in {encoding}:\n  \"{display}\".\n  \
             Defaulting to 7-bit ASCII with unknown characters replaced by '?'.\n  \
             To change encoding when loading a file: loadFile(encoding=\"ISO-XXXX-YY\").\n  \
             To change it in a package: add a file package.encoding at the top-level.\n  \
             Note: The Modelica Language Specification only allows files encoded in UTF-8."
        );
        super::add_syntax_message(
            super::SyntaxSeverity::Warning,
            message,
            start_line,
            start_col,
            start_line,
            start_col + len as u32,
        );
    }

    /// `SESCAPE` (BaseModelica_Lexer.g): a backslash escaping a byte that is not
    /// one of the Modelica escape characters is kept verbatim (`\` treated as
    /// `\\`) with a warning. The diagnostic spans from the opening quote of the
    /// string to the real line:col just past the offending byte.
    ///
    /// (The C lexer historically reported a synthetic end column,
    /// `start_col + byteLength`, on the *start* line, which gives a nonsensical
    /// position when the string contains newlines; it has been corrected to use
    /// the real position too.)
    fn warn_invalid_escape(&self, c: char, start_line: u32, start_col: u32) {
        if matches!(c, '\'' | '"' | '\\' | '?' | 'a' | 'b' | 'f' | 'n' | 'r' | 't' | 'v') {
            return;
        }
        let reason = if c.is_ascii() {
            format!("\\{c} is not a valid Modelica escape sequence")
        } else {
            // The C lexer inspects the raw byte; any non-ASCII char starts a
            // UTF-8 sequence here (Rust already validated the encoding).
            "the next byte is the start of a UTF-8 character and thus not a valid Modelica escape sequence".to_owned()
        };
        super::add_syntax_message(
            super::SyntaxSeverity::Warning,
            format!("Lexer treating \\ as \\\\, since {reason}."),
            start_line,
            start_col,
            self.line,
            self.col,
        );
    }

    /// Lex a quoted identifier; the opening `'` has already been consumed.
    fn lex_qident(&mut self) -> Result<TokenKind, LexError> {
        let start = self.pos - 1;
        loop {
            match self.advance() {
                None => return Err(self.err("unterminated quoted identifier")),
                Some('\'') => break,
                Some('\\') => {
                    if self.advance().is_none() {
                        return Err(self.err("unterminated escape sequence in quoted identifier"));
                    }
                }
                Some(_) => {}
            }
        }
        Ok(TokenKind::Ident(self.src[start..self.pos].into()))
    }

    /// Lex a numeric literal; its first digit has already been consumed.
    ///
    /// Grammar rule (from BaseModelica_Lexer.g):
    ///   `(DIGIT)+ ('.' (DIGIT)*)? EXPONENT?`
    ///
    /// A `.` that immediately follows digits is *always* consumed as part of
    /// the real number, even if no further digits follow.  This matches the
    /// greedy ANTLR behaviour: `1.+2` lexes as `Real(1.0) Plus Int(2)`, not
    /// `Int(1) PlusEw Int(2)`.
    fn lex_number(&mut self) -> Result<TokenKind, LexError> {
        let start = self.pos - 1;
        let mut is_real = false;

        while matches!(self.peek(), Some('0'..='9')) {
            self.advance();
        }

        // Optional decimal part: consume '.' that directly follows digits.
        // Exception: do NOT consume if a second '.' follows (would be two DOTs).
        if self.peek() == Some('.') && self.peek2() != Some('.') {
            is_real = true;
            self.advance(); // '.'
            while matches!(self.peek(), Some('0'..='9')) {
                self.advance();
            }
        }

        // Optional exponent.
        if matches!(self.peek(), Some('e') | Some('E')) {
            is_real = true;
            self.advance();
            if matches!(self.peek(), Some('+') | Some('-')) {
                self.advance();
            }
            if !matches!(self.peek(), Some('0'..='9')) {
                return Err(self.err("expected digits after exponent"));
            }
            while matches!(self.peek(), Some('0'..='9')) {
                self.advance();
            }
        }
        let s = &self.src[start..self.pos];

        if is_real {
            match s.parse::<f64>() {
                Ok(n) if n.is_finite() => {
                    // strtod (Modelica.g UNSIGNED_NUMBER) warns and converts to
                    // 0.0 when a non-zero literal underflows to zero (errno ==
                    // ERANGE, |d| <= DBL_MIN). Subnormals that round to a
                    // non-zero value (e.g. 4.94e-324) are kept silently; only a
                    // literal whose significand is non-zero yet parses to 0.0 is
                    // an underflow.
                    let significand = s.split(['e', 'E']).next().unwrap_or(s);
                    if n == 0.0 && significand.bytes().any(|b| (b'1'..=b'9').contains(&b)) {
                        let col1 = self.col - s.chars().count() as u32;
                        super::add_syntax_message(
                            super::SyntaxSeverity::Warning,
                            format!(
                                "Underflow: {s} cannot be represented by a double on this machine. It will be converted to 0.0."
                            ),
                            self.line,
                            col1,
                            self.line,
                            self.col,
                        );
                        Ok(TokenKind::Real(0.0, "0.0".into()))
                    } else {
                        Ok(TokenKind::Real(n, s.into()))
                    }
                }
                Ok(_) => Err(self.err(format!("real literal '{}' is infinite or NaN, which is not allowed", s))),
                Err(e) => Err(self.err(format!("invalid real literal '{}': {}", s, e))),
            }
        } else {
            match s.parse::<i32>() {
                Ok(n) => Ok(TokenKind::Int(n)),
                Err(_) => {
                    // The C parser (`Modelica.g` `primary`, the strtol/strtod
                    // fallback) turns an integer literal that does not fit
                    // `modelica_integer` into a Real literal with a warning.
                    // The port's modelica_integer is i32, so this matches the
                    // 32-bit build of omc. (The 31/63-bit MMC fixnum
                    // truncation branch does not apply: the port's integers
                    // are not tagged.)
                    match s.parse::<f64>() {
                        Ok(d) if d.is_finite() => {
                            let col1 = self.col - s.chars().count() as u32;
                            super::add_syntax_message(
                                super::SyntaxSeverity::Warning,
                                format!("Modelica only supports 32-bit signed integers! Transforming: {s} into a real"),
                                self.line,
                                col1,
                                self.line,
                                self.col,
                            );
                            Ok(TokenKind::Real(d, s.into()))
                        }
                        _ => Err(self.err(format!(
                            "Number is too large to be represented by a double on this machine: {s}"
                        ))),
                    }
                }
            }
        }
    }

    /// Lex a real literal that begins with `.digit…`; the leading `.` has
    /// already been consumed.
    fn lex_dot_number(&mut self) -> Result<TokenKind, LexError> {
        let mut s = String::from("0.");
        while matches!(self.peek(), Some('0'..='9')) {
            s.push(self.advance().unwrap());
        }
        if matches!(self.peek(), Some('e') | Some('E')) {
            s.push(self.advance().unwrap());
            if matches!(self.peek(), Some('+') | Some('-')) {
                s.push(self.advance().unwrap());
            }
            if !matches!(self.peek(), Some('0'..='9')) {
                return Err(self.err("expected digits after exponent"));
            }
            while matches!(self.peek(), Some('0'..='9')) {
                s.push(self.advance().unwrap());
            }
        }
        match s.parse::<f64>() {
            Ok(n) if n.is_finite() => Ok(TokenKind::Real(n, s[1..].into())),
            Ok(_) => Err(self.err(format!("real literal '{}' is infinite or NaN, which is not allowed", s))),
            Err(e) => Err(self.err(format!("invalid real literal '{}': {}", s, e))),
        }
    }

    #[inline(always)]
    fn next_token(&mut self) -> Result<Option<Token>, LexError> {
        self.skip_whitespace_and_comments()?;

        let line = self.line;
        let col = self.col;

        let c = match self.advance() {
            None => return Ok(None),
            Some(c) => c,
        };

        let kind = match c {
            // UTF-8 BOM (U+FEFF, a single Rust char)
            '\u{FEFF}' => TokenKind::BOM,

            '(' => TokenKind::LParen,
            ')' => TokenKind::RParen,
            '[' => TokenKind::LBracket,
            ']' => TokenKind::RBracket,
            '{' => TokenKind::LBrace,
            '}' => TokenKind::RBrace,
            ',' => TokenKind::Comma,
            ';' => TokenKind::Semi,
            '%' => TokenKind::Percent,
            '+' => TokenKind::Plus,
            '-' => TokenKind::Minus,
            '*' => TokenKind::Star,
            '^' => TokenKind::Power,

            '/' => {
                // Note: '//' and '/*' are handled by skip_whitespace_and_comments
                // before we get here, so bare '/' is always division.
                TokenKind::Slash
            }

            '=' => {
                if self.peek() == Some('=') {
                    self.advance();
                    TokenKind::EqEq
                } else {
                    TokenKind::Equal
                }
            }

            '<' => match self.peek() {
                Some('=') => {
                    self.advance();
                    TokenKind::Leq
                }
                Some('>') => {
                    self.advance();
                    TokenKind::NotEq
                }
                _ => TokenKind::Less,
            },

            '>' => {
                if self.peek() == Some('=') {
                    self.advance();
                    TokenKind::Geq
                } else {
                    TokenKind::Greater
                }
            }

            ':' => {
                if self.peek() == Some('=') {
                    self.advance();
                    TokenKind::Assign
                } else if self.peek() == Some(':') {
                    self.advance();
                    TokenKind::ColonColon
                } else {
                    TokenKind::Colon
                }
            }

            '.' => match self.peek() {
                Some('0'..='9') => self.lex_dot_number()?,
                Some('+') => {
                    self.advance();
                    TokenKind::PlusEw
                }
                Some('-') => {
                    self.advance();
                    TokenKind::MinusEw
                }
                Some('*') => {
                    self.advance();
                    TokenKind::StarEw
                }
                Some('/') => {
                    self.advance();
                    TokenKind::SlashEw
                }
                Some('^') => {
                    self.advance();
                    TokenKind::PowerEw
                }
                _ => TokenKind::Dot,
            },

            '"' => self.lex_string(line, col)?,

            '\'' => self.lex_qident()?,

            // Dollar-prefixed OpenModelica extensions and $overload.
            '$' => {
                let mut word = String::from("$");
                while matches!(self.peek(), Some(c) if c.is_alphanumeric() || c == '_') {
                    word.push(self.advance().unwrap());
                }
                match word.as_str() {
                    "$Code" => TokenKind::Code,
                    "$TypeName" => TokenKind::CodeName,
                    "$Expression" => TokenKind::CodeExp,
                    "$Var" => TokenKind::CodeVar,
                    "$annotation" => TokenKind::CodeAnnotation,
                    "$overload" => TokenKind::Overload,
                    // $cpuTime and other $-prefixed identifiers become Ident.
                    _ => TokenKind::Ident(word.into()),
                }
            }

            // Identifiers and keywords.
            c if c.is_ascii_alphabetic() || c == '_' => {
                let start = self.pos - 1;
                loop {
                    match self.peek_byte() {
                        Some(b) if b.is_ascii_alphanumeric() || b == b'_' => {
                            self.pos += 1;
                            self.col += 1;
                        }
                        Some(b) if b >= 0x80 && self.peek().is_some_and(char::is_alphanumeric) => {
                            self.advance();
                        }
                        _ => break,
                    }
                }
                self.keyword_or_ident(&self.src[start..self.pos])
            }

            // Numeric literals.
            c if c.is_ascii_digit() => self.lex_number()?,

            // Non-standard but tolerated (with error in original grammar):
            // '&&' → And, '||' → Or, '!' → Not.
            '&' if self.peek() == Some('&') => {
                self.advance();
                TokenKind::And
            }
            '|' if self.peek() == Some('|') => {
                self.advance();
                TokenKind::Or
            }
            '|' => TokenKind::Pipe,
            '!' => TokenKind::Not,

            other => {
                return Err(LexError {
                    line,
                    col,
                    message: format!("unexpected character: {:?}", other),
                });
            }
        };

        Ok(Some(Token { kind, line, col }))
    }
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Lex a Modelica / MetaModelica source string into a token stream.
///
/// `grammar` controls which keywords are active:
/// - [`Grammar::MetaModelica`]: all extensions enabled
/// - [`Grammar::Modelica3`]: `stream`, `pure`, `impure` are keywords
/// - [`Grammar::Modelica2`]: those three are plain identifiers
///
/// All other keyword sets (`optimization`, `constraint`, and the base keyword
/// set) are grammar-independent.
pub fn lex(src: &str, grammar: Grammar) -> Result<Vec<Token>, LexError> {
    let mut lexer = Lexer::new(src, &grammar);
    let mut tokens = Vec::new();
    while let Some(tok) = lexer.next_token()? {
        tokens.push(tok);
    }
    Ok(tokens)
}

/// Same as [`lex`], but also returns the line/block comments encountered
/// between tokens, in source order. The comment stream is independent of the
/// token stream so the parser can choose checkpoint boundaries (places where
/// no further backtracking is possible) and splice the captured comments back
/// into the AST.
pub fn lex_with_comments(src: &str, grammar: Grammar) -> Result<(Vec<Token>, Vec<CommentToken>), LexError> {
    let mut lexer = Lexer::new(src, &grammar);
    lexer.record_comments = true;
    let mut tokens = Vec::with_capacity(src.len() / 8);
    while let Some(tok) = lexer.next_token()? {
        tokens.push(tok);
    }
    Ok((tokens, lexer.comments))
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> Vec<TokenKind> {
        lex(src, Grammar::MetaModelica)
            .unwrap()
            .into_iter()
            .map(|t| t.kind)
            .collect()
    }

    #[test]
    fn test_words_table() {
        let src = include_str!("lexer.rs");
        let start = src.find("fn keyword_or_ident").unwrap();
        let body = &src[start..start + src[start..].find("\n    }\n").unwrap()];
        let mut keywords: Vec<&str> = body
            .lines()
            .filter_map(|l| l.trim_start().strip_prefix('"')?.split_once('"'))
            .filter(|(_, rest)| rest.contains("=>"))
            .map(|(w, _)| w)
            .collect();
        keywords.sort();
        keywords.dedup();
        let mut table = WORDS[..N_KEYWORDS].to_vec();
        table.sort();
        assert_eq!(keywords, table);
        for (w, s) in WORDS[N_KEYWORDS..].iter().zip(COMMON_IDENTS.iter()) {
            assert_eq!(*w, s.as_str());
        }
        for w in WORDS {
            assert!(!matches!(lookup_word(w), Word::Other), "{w}");
        }
    }

    #[test]
    fn test_keywords() {
        assert_eq!(
            kinds("algorithm equation model"),
            vec![TokenKind::Algorithm, TokenKind::Equation, TokenKind::Model,]
        );
    }

    #[test]
    #[cfg(feature = "metamodelica_sources")]
    fn test_meta_keywords() {
        assert_eq!(
            kinds("match matchcontinue case"),
            vec![TokenKind::Match, TokenKind::Matchcontinue, TokenKind::Case,]
        );
        // In Modelica3, 'match' is just an identifier.
        let toks = lex("match", Grammar::Modelica3).unwrap();
        assert_eq!(toks[0].kind, TokenKind::Ident("match".into()));
    }

    #[test]
    fn test_wildcards() {
        assert_eq!(kinds("_ __"), vec![TokenKind::Wild, TokenKind::Allwild]);
        // In Modelica3, _ and __ are plain identifiers.
        let toks = lex("_ __", Grammar::Modelica3).unwrap();
        assert_eq!(toks[0].kind, TokenKind::Ident("_".into()));
        assert_eq!(toks[1].kind, TokenKind::Ident("__".into()));
        // _foo is always an identifier.
        assert_eq!(kinds("_foo"), vec![TokenKind::Ident("_foo".into())]);
    }

    #[test]
    fn test_stream_pure_impure() {
        assert_eq!(
            lex("stream pure impure", Grammar::Modelica3)
                .unwrap()
                .iter()
                .map(|t| &t.kind)
                .collect::<Vec<_>>(),
            vec![&TokenKind::Stream, &TokenKind::Pure, &TokenKind::Impure],
        );
        // In Modelica2 these are identifiers.
        let toks = lex("stream pure impure", Grammar::Modelica2).unwrap();
        assert!(matches!(&toks[0].kind, TokenKind::Ident(s) if &**s == "stream"));
        assert!(matches!(&toks[1].kind, TokenKind::Ident(s) if &**s == "pure"));
        assert!(matches!(&toks[2].kind, TokenKind::Ident(s) if &**s == "impure"));
    }

    #[test]
    fn test_literals() {
        let toks = lex(r#"42 3.14 1.0e5 .5 "hello\nworld" 'quoted ident'"#, Grammar::Modelica3).unwrap();
        assert_eq!(toks[0].kind, TokenKind::Int(42));
        assert_eq!(toks[1].kind, TokenKind::Real(3.14, "3.14".into()));
        assert_eq!(toks[2].kind, TokenKind::Real(1.0e5, "1.0e5".into()));
        assert_eq!(
            toks[3],
            Token {
                kind: TokenKind::Real(0.5, ".5".into()),
                line: 1,
                col: 15
            }
        );
        assert_eq!(toks[4].kind, TokenKind::Str("hello\\nworld".into()));
        assert_eq!(toks[5].kind, TokenKind::Ident("'quoted ident'".into()));
    }

    #[test]
    fn test_operators() {
        let toks = lex(":= :: .+ .* <= <> ==", Grammar::MetaModelica).unwrap();
        let ks: Vec<_> = toks.iter().map(|t| &t.kind).collect();
        assert_eq!(
            ks,
            vec![
                &TokenKind::Assign,
                &TokenKind::ColonColon,
                &TokenKind::PlusEw,
                &TokenKind::StarEw,
                &TokenKind::Leq,
                &TokenKind::NotEq,
                &TokenKind::EqEq,
            ]
        );
    }

    #[test]
    fn test_positions() {
        let toks = lex("a\nb", Grammar::Modelica3).unwrap();
        assert_eq!((toks[0].line, toks[0].col), (1, 1));
        assert_eq!((toks[1].line, toks[1].col), (2, 1));
    }

    #[test]
    fn test_end_pos() {
        // Single-char token
        let toks = lex("+", Grammar::Modelica3).unwrap();
        assert_eq!(toks[0].end_pos(), (1, 1));

        // Two-char token
        let toks = lex(":=", Grammar::Modelica3).unwrap();
        assert_eq!(toks[0].end_pos(), (1, 2));

        // Keyword
        let toks = lex("algorithm", Grammar::Modelica3).unwrap();
        assert_eq!(toks[0].end_pos(), (1, 9));

        // Identifier
        let toks = lex("foo", Grammar::Modelica3).unwrap();
        assert_eq!(toks[0].end_pos(), (1, 3));

        // Integer literal
        let toks = lex("42", Grammar::Modelica3).unwrap();
        assert_eq!(toks[0].end_pos(), (1, 2));

        // Real literal
        let toks = lex("3.14", Grammar::Modelica3).unwrap();
        assert_eq!(toks[0].end_pos(), (1, 4));

        // String literal (single-line)
        let toks = lex(r#""hello""#, Grammar::Modelica3).unwrap();
        assert_eq!(toks[0].end_pos(), (1, 7));

        // String literal with embedded newline
        let toks = lex("\"a\nb\"", Grammar::Modelica3).unwrap();
        assert_eq!(toks[0].end_pos(), (2, 2));

        // Token not at column 1
        let toks = lex("ab cd", Grammar::Modelica3).unwrap();
        assert_eq!(toks[0].end_pos(), (1, 2));
        assert_eq!(toks[1].end_pos(), (1, 5));
    }

    #[test]
    fn test_real_then_plus() {
        // '1.+2' → Real(1.0) Plus Int(2), matching ANTLR greedy behaviour.
        let toks = lex("1.+2", Grammar::Modelica3).unwrap();
        assert_eq!(toks[0].kind, TokenKind::Real(1.0, "1.".into()));
        assert_eq!(toks[1].kind, TokenKind::Plus);
        assert_eq!(toks[2].kind, TokenKind::Int(2));
    }

    #[test]
    fn test_elementwise_after_ident() {
        // 'a.+b' → Ident Plus-EW Ident.
        let toks = lex("a.+b", Grammar::Modelica3).unwrap();
        assert_eq!(toks[0].kind, TokenKind::Ident("a".into()));
        assert_eq!(toks[1].kind, TokenKind::PlusEw);
        assert_eq!(toks[2].kind, TokenKind::Ident("b".into()));
    }

    #[test]
    fn test_comments() {
        let toks = lex("a // line comment\nb /* block */ c", Grammar::Modelica3).unwrap();
        let ks: Vec<_> = toks.iter().map(|t| &t.kind).collect();
        assert_eq!(
            ks,
            vec![
                &TokenKind::Ident("a".into()),
                &TokenKind::Ident("b".into()),
                &TokenKind::Ident("c".into()),
            ]
        );
    }

    #[test]
    fn test_dollar_tokens() {
        let toks = lex("$Code $TypeName $Expression $Var $overload", Grammar::MetaModelica).unwrap();
        let ks: Vec<_> = toks.iter().map(|t| &t.kind).collect();
        assert_eq!(
            ks,
            vec![
                &TokenKind::Code,
                &TokenKind::CodeName,
                &TokenKind::CodeExp,
                &TokenKind::CodeVar,
                &TokenKind::Overload,
            ]
        );
    }

    #[test]
    fn test_comments_captured() {
        let (toks, comments) = lex_with_comments("a // hi\nb /* block\ncomment */ c", Grammar::Modelica3).unwrap();
        let ks: Vec<_> = toks.iter().map(|t| &t.kind).collect();
        assert_eq!(
            ks,
            vec![
                &TokenKind::Ident("a".into()),
                &TokenKind::Ident("b".into()),
                &TokenKind::Ident("c".into()),
            ]
        );
        assert_eq!(comments.len(), 2);
        assert_eq!(comments[0].kind, CommentKind::Line);
        // The line comment's text includes its terminating newline, matching
        // ANTLR3's `LINE_COMMENT : '//' (~('\r'|'\n')*) (NL|EOF)`.
        assert_eq!(&*comments[0].text, "// hi\n");
        assert_eq!((comments[0].line, comments[0].col), (1, 3));
        assert_eq!(comments[1].kind, CommentKind::Block);
        assert_eq!(&*comments[1].text, "/* block\ncomment */");
        assert_eq!((comments[1].line, comments[1].col), (2, 3));
        assert_eq!(comments[1].end_line, 3);
    }

    #[test]
    fn lex_codegen_c() {
        let code = std::fs::read_to_string("tests/data/CodegenC.mo").expect("CodegenC.mo not found");
        let result = lex(&code, Grammar::MetaModelica);
        if let Some(err) = &result.err() {
            assert!(false, "expected CodegenC.mo to lex, got: {}", err);
        }
    }
}
