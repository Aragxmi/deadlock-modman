//! Turn the HTML of descriptions and comments into simple text blocks.
//! Pictures and videos become links. Scripts and styles are dropped.

use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mark {
    #[default]
    None,
    /// Words such as "broken" or "not working".
    Problem,
    /// Words such as "works" or "fixed".
    Good,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub link: Option<Arc<str>>,
    pub mark: Mark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text,
    Heading,
    Item(u8),
    Quote,
    Code,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub kind: Kind,
    pub spans: Vec<Span>,
}

const BLOCKS_MAX: usize = 1500;

#[derive(Default)]
struct Builder {
    out: Vec<Block>,
    spans: Vec<Span>,
    bold: u32,
    italic: u32,
    quote: u32,
    code: u32,
    list: u8,
    in_item: bool,
    heading: bool,
    link: Option<Arc<str>>,
}

impl Builder {
    fn text(&mut self, raw: &str) {
        let decoded = html_escape::decode_html_entities(raw);
        let mut text = String::with_capacity(decoded.len());
        let mut gap = self.spans.last().is_none_or(|s| s.text.ends_with([' ', '\n']));
        for c in decoded.chars() {
            if self.code > 0 {
                text.push(if c == '\t' { ' ' } else { c });
            } else if c.is_whitespace() {
                if !gap {
                    text.push(' ');
                }
                gap = true;
            } else if !c.is_control() && !matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}') {
                text.push(c);
                gap = false;
            }
        }
        self.push(text);
    }

    fn push(&mut self, text: String) {
        if text.is_empty() {
            return;
        }
        let span = Span { text, bold: self.bold > 0, italic: self.italic > 0, link: self.link.clone(), mark: Mark::None };
        match self.spans.last_mut() {
            Some(last) if last.bold == span.bold && last.italic == span.italic && last.link == span.link => last.text += &span.text,
            _ => self.spans.push(span),
        }
    }

    fn end_block(&mut self) {
        let mut spans = std::mem::take(&mut self.spans);
        while let Some(last) = spans.last_mut() {
            last.text.truncate(last.text.trim_end().len());
            if !last.text.is_empty() {
                break;
            }
            spans.pop();
        }
        if spans.is_empty() || self.out.len() >= BLOCKS_MAX {
            return;
        }
        let kind = if self.heading {
            Kind::Heading
        } else if self.code > 0 {
            Kind::Code
        } else if self.in_item {
            // Only the first block of an item gets a bullet.
            self.in_item = false;
            Kind::Item(self.list.max(1))
        } else if self.quote > 0 {
            Kind::Quote
        } else {
            Kind::Text
        };
        self.out.push(Block { kind, spans });
    }

    fn tag(&mut self, name: &str, close: bool, attrs: &str) {
        let step = |n: &mut u32| *n = if close { n.saturating_sub(1) } else { *n + 1 };
        match name {
            "b" | "strong" => step(&mut self.bold),
            "i" | "em" => step(&mut self.italic),
            "br" => self.end_block(),
            "p" | "div" | "tr" | "table" | "section" | "article" | "center" | "hr" | "details" | "summary" => self.end_block(),
            "td" | "th" if close => self.text(" "),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.end_block();
                self.heading = !close;
            }
            "blockquote" => {
                self.end_block();
                step(&mut self.quote);
            }
            "pre" => {
                self.end_block();
                step(&mut self.code);
            }
            "ul" | "ol" => {
                self.end_block();
                self.list = if close { self.list.saturating_sub(1) } else { self.list.saturating_add(1).min(5) };
                self.in_item = false;
            }
            "li" => {
                self.end_block();
                self.in_item = !close;
            }
            "a" => self.link = if close { None } else { attr(attrs, "href").and_then(web_link) },
            "img" if !close => {
                let alt = attr(attrs, "alt").unwrap_or_default();
                match attr(attrs, "src").and_then(web_link) {
                    _ if (1..=4).contains(&alt.chars().count()) => self.push(alt), // a smiley
                    Some(src) if self.link.is_none() => {
                        self.link = Some(src);
                        self.push("[picture]".into());
                        self.link = None;
                        self.push(" ".into());
                    }
                    _ => {}
                }
            }
            "iframe" if !close => {
                if let Some(src) = attr(attrs, "src").and_then(web_link) {
                    let old = self.link.replace(src);
                    self.push("[video]".into());
                    self.link = old;
                    self.push(" ".into());
                }
            }
            _ => {}
        }
    }
}

/// Only normal web addresses can become links.
fn web_link(raw: String) -> Option<Arc<str>> {
    let url = if let Some(rest) = raw.strip_prefix("//") { format!("https://{rest}") } else { raw };
    let low = url.to_ascii_lowercase();
    (low.starts_with("https://") || low.starts_with("http://")).then(|| url.split_whitespace().collect::<String>().into())
}

fn attr(attrs: &str, name: &str) -> Option<String> {
    let mut rest = attrs;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        let end = rest.find(|c: char| c.is_whitespace() || c == '=')?;
        let key = &rest[..end];
        rest = rest[end..].trim_start();
        let Some(after) = rest.strip_prefix('=') else { continue };
        let after = after.trim_start();
        let (value, next) = match after.chars().next() {
            Some(q @ ('"' | '\'')) => {
                let body = &after[1..];
                let end = body.find(q)?;
                (&body[..end], &body[end + 1..])
            }
            _ => after.split_at(after.find(char::is_whitespace).unwrap_or(after.len())),
        };
        if key.eq_ignore_ascii_case(name) {
            return Some(html_escape::decode_html_entities(value).trim().to_owned());
        }
        rest = next;
    }
}

pub fn parse(html: &str) -> Vec<Block> {
    let mut b = Builder::default();
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        b.text(&rest[..at]);
        rest = &rest[at..];
        if let Some(body) = rest.strip_prefix("<!--") {
            rest = body.find("-->").map_or("", |i| &body[i + 3..]);
            continue;
        }
        let close = rest.starts_with("</");
        let body = &rest[1 + usize::from(close)..];
        let len = body.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(body.len());
        if len == 0 {
            b.text("<"); // such as "x < 3"
            rest = &rest[1..];
            continue;
        }
        let name = body[..len].to_ascii_lowercase();
        let end = tag_end(&body[len..]).map(|i| len + i);
        let Some(end) = end else { break };
        b.tag(&name, close, body[len..end].trim_end_matches('/'));
        rest = &body[end + 1..];
        if !close && ["script", "style", "svg", "object", "noscript"].contains(&name.as_str()) {
            let stop = format!("</{name}");
            let low = rest.to_ascii_lowercase();
            rest = low.find(&stop).map_or("", |i| &rest[i..]);
        }
    }
    b.text(rest);
    b.end_block();
    b.out
}

/// The end of a tag. A ">" inside quotes does not count.
fn tag_end(s: &str) -> Option<usize> {
    let mut quote = None;
    for (i, c) in s.char_indices() {
        match (quote, c) {
            (None, '>') => return Some(i),
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), c) if q == c => quote = None,
            _ => {}
        }
    }
    // A quote that never closes: take the first ">".
    s.find('>')
}

/// Words that show if a mod works. The longer phrases come first.
const PHRASES: &[(&str, Mark)] = &[
    ("no longer working", Mark::Problem), ("no longer works", Mark::Problem), ("no longer work", Mark::Problem),
    ("stopped working", Mark::Problem), ("does not work", Mark::Problem), ("doesn't work", Mark::Problem),
    ("doesnt work", Mark::Problem), ("didn't work", Mark::Problem), ("didnt work", Mark::Problem), ("don't work", Mark::Problem),
    ("dont work", Mark::Problem), ("isn't working", Mark::Problem), ("isnt working", Mark::Problem), ("not working", Mark::Problem),
    ("won't work", Mark::Problem), ("wont work", Mark::Problem), ("can't get it to work", Mark::Problem), ("not work", Mark::Problem),
    ("missing textures", Mark::Problem), ("missing texture", Mark::Problem), ("out of date", Mark::Problem), ("outdated", Mark::Problem),
    ("broken", Mark::Problem), ("crashes", Mark::Problem), ("crashing", Mark::Problem), ("crashed", Mark::Problem), ("crash", Mark::Problem),
    ("bugged", Mark::Problem), ("buggy", Mark::Problem), ("bugs", Mark::Problem), ("bug", Mark::Problem), ("glitched", Mark::Problem),
    ("invisible", Mark::Problem), ("still works", Mark::Good), ("works", Mark::Good), ("working", Mark::Good), ("fixed", Mark::Good),
    ("worked", Mark::Good),
    ("doesn't show", Mark::Problem), ("doesnt show", Mark::Problem), ("does not show", Mark::Problem), ("not showing", Mark::Problem),
    ("doesn't load", Mark::Problem), ("doesnt load", Mark::Problem), ("does not load", Mark::Problem), ("not loading", Mark::Problem),
    ("hasn't worked", Mark::Problem), ("hasnt worked", Mark::Problem), ("never worked", Mark::Problem), ("not fixed", Mark::Problem),
    ("needs an update", Mark::Problem), ("need an update", Mark::Problem),
];

/// Mark status words, so that the reader can find them fast.
pub fn mark_status(blocks: &mut [Block]) {
    for b in blocks {
        b.spans = std::mem::take(&mut b.spans).into_iter().flat_map(split_status).collect();
    }
}

fn split_status(span: Span) -> Vec<Span> {
    if span.link.is_some() {
        return vec![span];
    }
    // Same length as the text: only ASCII letters change, and a curly quote stays 3 bytes.
    let low = span.text.to_ascii_lowercase();
    let letter = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    let mut hits: Vec<(usize, usize, Mark)> = Vec::new();
    for &(phrase, mark) in PHRASES {
        for form in [phrase.to_owned(), phrase.replace('\'', "\u{2019}")] {
            for (at, _) in low.match_indices(&form) {
                let end = at + form.len();
                let whole = !letter(low[..at].chars().next_back()) && !letter(low[end..].chars().next());
                if whole && hits.iter().all(|h| end <= h.0 || at >= h.1) {
                    // "Is it fixed?" and "no bugs" say nothing about a problem.
                    let asks = low[end..].find(['.', '!', '?', '\n']).is_some_and(|i| low[end + i..].starts_with('?'));
                    let denied = mark == Mark::Problem && ["no ", "any ", "without "].iter().any(|w| low[..at].ends_with(w));
                    hits.push((at, end, if asks || denied { Mark::None } else { mark }));
                }
            }
        }
    }
    hits.sort_unstable_by_key(|h| h.0);
    let mut out = Vec::new();
    let mut pos = 0;
    let mut add = |a: usize, b: usize, mark: Mark| {
        if a < b {
            out.push(Span { text: span.text[a..b].to_owned(), mark, ..span.clone() });
        }
    };
    for (a, b, mark) in hits {
        add(pos, a, Mark::None);
        add(a, b, mark);
        pos = b;
    }
    add(pos, span.text.len(), Mark::None);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(html: &str) -> Vec<String> {
        parse(html).iter().map(|b| b.spans.iter().map(|s| s.text.as_str()).collect()).collect()
    }

    #[test]
    fn text_lists_and_links() {
        let b = parse("<h2>What it does</h2>Custom  scope\n&amp; more.<br><br>Use <a class='z' href=\"https://gamebanana.com/mods/1?a=1&amp;b=2\">this <b>mod</b></a>.<ul><li>One</li><li>Two</li></ul>");
        assert_eq!(b.iter().map(|b| b.kind).collect::<Vec<_>>(), [Kind::Heading, Kind::Text, Kind::Text, Kind::Item(1), Kind::Item(1)]);
        assert_eq!(b[1].spans[0].text, "Custom scope & more.");
        assert_eq!(b[2].spans[1].link.as_deref(), Some("https://gamebanana.com/mods/1?a=1&b=2"));
        assert!(b[2].spans[2].bold);
    }

    #[test]
    fn dangerous_or_broken_html() {
        assert_eq!(plain("a<script>alert('<b>')</script>b<style>x</style><!-- c -->d"), ["abd"]);
        assert_eq!(parse("<a href=\"javascript:x()\">y</a>")[0].spans[0].link, None);
        assert_eq!(plain("x < 3 and <3 <"), ["x < 3 and <3 <"]);
        assert_eq!(plain("<img src='https://a/b.png'>")[0], "[picture]");
        assert_eq!(plain("\u{202E}abc\u{200B}"), ["abc"]);
        let page = "<div a='1>2'><p>é<b>ü</b></p><ul><li>x</ul></div><iframe src='//y.com/v'></iframe>";
        for (i, _) in page.char_indices() {
            let _ = (parse(&page[..i]), parse(&page[i..]));
        }
    }

    #[test]
    fn status_words() {
        let mark = |t: &str| {
            let mut b = parse(t);
            mark_status(&mut b);
            b[0].spans.iter().filter(|s| s.mark != Mark::None).map(|s| (s.text.clone(), s.mark)).collect::<Vec<_>>()
        };
        assert_eq!(mark("It is NOT working, it crashed"), [("NOT working".into(), Mark::Problem), ("crashed".into(), Mark::Problem)]);
        assert_eq!(mark("doesn\u{2019}t work é"), [("doesn\u{2019}t work".into(), Mark::Problem)]);
        assert_eq!(mark("i forgot to add this lol fixed"), [("fixed".into(), Mark::Good)]);
        assert_eq!(mark("artworks and debugging"), []);
        assert_eq!(mark("Is it fixed? No bugs so far. It works."), [("works".into(), Mark::Good)]);
    }
}
