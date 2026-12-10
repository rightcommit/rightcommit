//! Checks on the interface scripts in web/ for mistakes the browser accepts without a word.
//!
//! The pages load web/*.js as classic scripts that share one global scope: a second global with
//! the same name replaces the first in every script. An object literal keeps the last of two
//! equal keys. A node once showed "Pi ([object Object])" because a label helper for provider ids
//! replaced the one that takes nodes, and the English dictionary carried 24 keys twice, six of
//! them with different translations.
//!
//! A small scanner stands in for a JavaScript parser: it knows strings, template literals,
//! comments, regular expressions and brackets, which is what these checks need.

use std::collections::{HashMap, HashSet};
use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Word(String),
    Text(String),
    Template,
    Punct(char),
}

/// A token, its line, and how many brackets enclose it.
type Scanned = (Token, usize, usize);

// Arrow, equality and strict equality get their own symbols so that `=` is only assignment.
const ARROW: char = '⇒';
const EQUALS: char = '≡';

/// After these a token starts an expression, so `/` opens a regular expression and `function`
/// or `class` names an expression, not a declaration.
fn expects_expression(previous: Option<&Token>) -> bool {
    match previous {
        None => true,
        Some(Token::Punct(p)) => "(,=:[!&|?{};+-*%<>~^".contains(*p) || *p == ARROW || *p == EQUALS,
        Some(Token::Word(w)) => matches!(w.as_str(), "return" | "typeof" | "void" | "new" | "await" | "yield" | "in" | "of"
            | "case" | "delete" | "throw" | "instanceof" | "default" | "export" | "else" | "do"),
        _ => false,
    }
}

fn ends_value(t: &Token) -> bool {
    match t {
        Token::Punct(p) => matches!(p, ')' | ']' | '}'),
        Token::Word(_) => !expects_expression(Some(t)),
        Token::Text(_) | Token::Template => true,
    }
}

fn scan(file: &str, src: &str) -> Vec<Scanned> {
    let c: Vec<char> = src.chars().collect();
    let (mut i, mut line) = (0, 1);
    // Open brackets; '$' marks the `${` of a template literal.
    let mut open: Vec<char> = Vec::new();
    let mut in_template = false;
    let mut out: Vec<Scanned> = Vec::new();
    let skip_string = |i: &mut usize, line: &mut usize, end: char| {
        while *i < c.len() && c[*i] != end {
            if c[*i] == '\\' { *i += 1; }
            if c.get(*i) == Some(&'\n') { *line += 1; }
            *i += 1;
        }
        assert!(*i < c.len(), "{file}:{line}: unterminated literal");
        *i += 1;
    };
    while i < c.len() {
        if in_template {
            while i < c.len() {
                match c[i] {
                    '\\' => { if c.get(i + 1) == Some(&'\n') { line += 1; } i += 2; }
                    '`' => { i += 1; in_template = false; break; }
                    '$' if c.get(i + 1) == Some(&'{') => { i += 2; open.push('$'); in_template = false; break; }
                    ch => { if ch == '\n' { line += 1; } i += 1; }
                }
            }
            continue;
        }
        let ch = c[i];
        let next = c.get(i + 1).copied();
        let depth = open.len();
        let at = line;
        match ch {
            '\n' => { line += 1; i += 1; }
            _ if ch.is_whitespace() => i += 1,
            '/' if next == Some('/') => { while i < c.len() && c[i] != '\n' { i += 1; } }
            '/' if next == Some('*') => {
                i += 2;
                while i < c.len() && !(c[i] == '*' && c.get(i + 1) == Some(&'/')) { if c[i] == '\n' { line += 1; } i += 1; }
                assert!(i < c.len(), "{file}:{line}: unterminated comment");
                i += 2;
            }
            '/' if expects_expression(out.last().map(|t| &t.0)) => {
                i += 1;
                let mut class = false;
                while i < c.len() && (class || c[i] != '/') {
                    assert!(c[i] != '\n', "{file}:{line}: unterminated regular expression");
                    match c[i] { '\\' => i += 1, '[' => class = true, ']' => class = false, _ => {} }
                    i += 1;
                }
                i += 1;
                while i < c.len() && c[i].is_ascii_alphabetic() { i += 1; }
                out.push((Token::Text(String::new()), at, depth));
            }
            '"' | '\'' => {
                let start = i + 1;
                i += 1;
                skip_string(&mut i, &mut line, ch);
                out.push((Token::Text(c[start..i - 1].iter().collect()), at, depth));
            }
            '`' => { out.push((Token::Template, at, depth)); i += 1; in_template = true; }
            '(' | '[' | '{' => { out.push((Token::Punct(ch), at, depth)); open.push(ch); i += 1; }
            ')' | ']' | '}' => {
                let opener = open.pop().unwrap_or_else(|| panic!("{file}:{line}: unbalanced {ch}"));
                i += 1;
                if opener == '$' && ch == '}' { in_template = true; continue; }
                assert_eq!(opener, match ch { ')' => '(', ']' => '[', _ => '{' }, "{file}:{line}: {ch} closes {opener}");
                out.push((Token::Punct(ch), at, open.len()));
            }
            '=' => {
                let token = match next {
                    Some('=') => { i += 1; while c.get(i + 1) == Some(&'=') { i += 1; } EQUALS }
                    Some('>') => { i += 1; ARROW }
                    _ => '=',
                };
                out.push((Token::Punct(token), at, depth));
                i += 1;
            }
            '!' | '<' | '>' => {
                i += 1;
                while c.get(i) == Some(&'=') { i += 1; }
                out.push((Token::Punct(ch), at, depth));
            }
            _ if ch.is_alphanumeric() || ch == '_' || ch == '$' => {
                let start = i;
                while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_' || c[i] == '$' || (c[start].is_ascii_digit() && c[i] == '.')) { i += 1; }
                out.push((Token::Word(c[start..i].iter().collect()), at, depth));
            }
            _ => { out.push((Token::Punct(ch), at, depth)); i += 1; }
        }
    }
    assert!(open.is_empty() && !in_template, "{file}: brackets left open at the end: {open:?}");
    out
}

fn word(t: Option<&Scanned>) -> Option<&str> {
    match t { Some((Token::Word(w), ..)) => Some(w), _ => None }
}

fn punct(t: Option<&Scanned>, p: char) -> bool {
    matches!(t, Some((Token::Punct(q), ..)) if *q == p)
}

/// The names a classic script adds to the global scope, with their lines: top-level function,
/// class, var, let and const declarations, and assignments to window.name anywhere.
fn globals(file: &str, src: &str) -> Vec<(String, usize)> {
    let t = scan(file, src);
    let mut names = Vec::new();
    let mut i = 0;
    while i < t.len() {
        let (token, line, depth) = &t[i];
        let previous = if i > 0 { Some(&t[i - 1].0) } else { None };
        if let Token::Word(w) = token {
            if matches!(w.as_str(), "window" | "globalThis") && !matches!(previous, Some(Token::Punct('.')))
                && punct(t.get(i + 1), '.') && punct(t.get(i + 3), '=')
                && let Some(name) = word(t.get(i + 2)) {
                names.push((name.to_string(), *line));
            }
            // A declaration starts a statement: at the top level, after `;`, `}`, the start of the
            // file, or a complete value on an earlier line.
            let statement = *depth == 0 && match previous {
                None | Some(Token::Punct(';' | '}')) => true,
                Some(Token::Punct('.')) => false,
                _ => !expects_expression(previous),
            };
            if statement && matches!(w.as_str(), "function" | "class") {
                let at = if punct(t.get(i + 1), '*') { i + 2 } else { i + 1 };
                if let Some(name) = word(t.get(at)) { names.push((name.to_string(), *line)); }
            }
            if statement && matches!(w.as_str(), "var" | "let" | "const") {
                if let Some(name) = word(t.get(i + 1)) { names.push((name.to_string(), *line)); }
                // Further declarators: `, name =` at the top level, until the statement ends.
                let mut j = i + 2;
                while j < t.len() {
                    let (tok, l, d) = &t[j];
                    if *d == 0 {
                        if punct(t.get(j), ';') { break; }
                        // A word on a new line after a complete value starts the next statement.
                        if *l > t[j - 1].1 && ends_value(&t[j - 1].0) && matches!(tok, Token::Word(w) if !matches!(w.as_str(), "in" | "of" | "instanceof")) { break; }
                        if punct(t.get(j), ',') && let Some(name) = word(t.get(j + 1))
                            && (punct(t.get(j + 2), '=') || punct(t.get(j + 2), ',') || punct(t.get(j + 2), ';')) {
                            names.push((name.to_string(), t[j + 1].1));
                        }
                    }
                    j += 1;
                }
                i = j;
                continue;
            }
        }
        i += 1;
    }
    names
}

/// Keys written twice in one object literal, with the lines of both.
fn duplicate_keys(file: &str, src: &str) -> Vec<(String, usize, usize)> {
    let t = scan(file, src);
    let mut objects: Vec<Option<HashMap<String, usize>>> = Vec::new();
    let mut found = Vec::new();
    for i in 0..t.len() {
        match &t[i].0 {
            Token::Punct('{') => objects.push(Some(HashMap::new())),
            Token::Punct('(' | '[') => objects.push(None),
            Token::Punct('}' | ')' | ']') => { objects.pop(); }
            Token::Text(key) | Token::Word(key)
                if i > 0 && (punct(t.get(i - 1), '{') || punct(t.get(i - 1), ',')) && punct(t.get(i + 1), ':') =>
            {
                if let Some(Some(keys)) = objects.last_mut() && let Some(first) = keys.insert(key.clone(), t[i].1) {
                    found.push((key.clone(), first, t[i].1));
                }
            }
            _ => {}
        }
    }
    found
}

fn web() -> &'static Path { Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/web")) }

fn read(path: &Path) -> String { std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display())) }

fn scripts() -> Vec<String> {
    let mut files: Vec<String> = std::fs::read_dir(web()).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".js")).collect();
    files.sort();
    files
}

/// Each page with the scripts it loads, in order.
fn pages() -> Vec<(String, Vec<String>)> {
    let mut pages: Vec<(String, Vec<String>)> = std::fs::read_dir(web()).unwrap().map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "html"))
        .map(|p| {
            let html = read(&p);
            let scripts = html.split("<script src=\"/").skip(1).map(|s| s.split('"').next().unwrap().to_string()).collect();
            (p.file_name().unwrap().to_string_lossy().into_owned(), scripts)
        })
        .collect();
    pages.sort();
    pages
}

#[test]
fn every_script_is_loaded_by_a_page_these_checks_read() {
    let loaded: HashSet<String> = pages().into_iter().flat_map(|(_, scripts)| scripts).collect();
    for script in scripts() {
        assert!(loaded.contains(&script), "web/{script} is not loaded with <script src=\"/{script}\"> by any page in web/: \
            the check on global names cannot see it");
    }
}

#[test]
fn scripts_on_one_page_declare_each_global_once() {
    for (page, scripts) in pages() {
        let mut seen: HashMap<String, String> = HashMap::new();
        for script in scripts {
            for (name, line) in globals(&script, &read(&web().join(&script))) {
                let here = format!("{script}:{line}");
                if let Some(first) = seen.insert(name.clone(), here.clone()) {
                    panic!("{page} loads two globals named {name}, at {first} and {here}: the second replaces the first");
                }
            }
        }
    }
}

#[test]
fn objects_in_scripts_write_each_key_once() {
    for script in scripts() {
        let duplicates = duplicate_keys(&script, &read(&web().join(&script)));
        assert!(duplicates.is_empty(), "web/{script} writes keys twice, and the last one wins: {}",
            duplicates.iter().map(|(k, a, b)| format!("{k:?} at lines {a} and {b}")).collect::<Vec<_>>().join(", "));
    }
}

#[test]
fn the_checks_see_what_they_look_for() {
    let src = "'use strict';\nfunction label(n){return n.id}\nconst a=1,b=x(1,2),c=/re}/g;\nlet s=`x${ {k:1}.k }y`;\n\
        (()=>{function inner(){} window.shared=()=>1;})();\nclass View{}\nvar d=a?b:c\nasync function* gen(){}\n\
        const e=function named(){};\nfunction label(id){return 'Pi ('+id+')'}\nconst o={\"k\":1,k2:{k:2},\"k\":3};";
    let names: Vec<String> = globals("sample.js", src).into_iter().map(|(n, _)| n).collect();
    assert_eq!(names, ["label", "a", "b", "c", "s", "shared", "View", "d", "gen", "e", "label", "o"]);
    assert_eq!(duplicate_keys("sample.js", src), [("k".to_string(), 11, 11)]);
}
