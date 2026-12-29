//! Match CSS against the existing DOM path. The path ends at the candidate.
use super::{css_values, find_close_brace, parse_decls, Element, Node, Rule};

type Weight = (u32, u32, u32);
type Viewport = (f32, f32);

/// Locate punctuation outside strings, functional pseudo-classes and attributes.
fn boundary(input: &str, stop: impl Fn(char) -> bool) -> usize {
    let (mut quote, mut depth, mut escaped) = (None, 0usize, false);
    for (i, c) in input.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if c == '\\' {
            escaped = true;
            continue;
        }
        if let Some(q) = quote {
            if q == c {
                quote = None;
            }
        } else if depth == 0 && stop(c) {
            return i;
        } else {
            match c {
                '"' | '\'' => quote = Some(c),
                '(' | '[' => depth += 1,
                ')' | ']' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
    }
    input.len()
}

fn tokens(mut s: &str) -> Option<Vec<String>> {
    let mut out = vec![];
    let mut need_compound = true;
    loop {
        s = s.trim_start();
        if s.is_empty() {
            break;
        }
        if out.len() >= 64 {
            return None;
        }
        if let Some(next) = s.strip_prefix('>') {
            if need_compound {
                return None;
            }
            out.push(">".into());
            s = next;
            need_compound = true;
        } else {
            let end = boundary(s, |c| {
                c.is_ascii_whitespace() || matches!(c, '>' | '+' | '~')
            });
            if end == 0 {
                return None;
            }
            out.push(s[..end].to_owned());
            s = &s[end..];
            need_compound = false;
        }
    }
    (!need_compound).then_some(out)
}

fn ident(s: &mut &str) -> Option<String> {
    let mut out = String::new();
    let mut escaped = false;
    for c in s.chars() {
        if escaped {
            out.push(c);
            escaped = false
        } else if c == '\\' {
            escaped = true
        } else if c.is_alphanumeric() || matches!(c, '_' | '-') || !c.is_ascii() {
            out.push(c)
        } else {
            break;
        }
        *s = &s[c.len_utf8()..];
    }
    (!escaped && !out.is_empty()).then_some(out)
}

fn group<'a>(s: &mut &'a str, close: char) -> Option<&'a str> {
    let end = boundary(s, |c| c == close);
    let value = &s[..end];
    *s = s.get(end + 1..)?;
    Some(value)
}

fn attribute(mut input: &str, el: Option<&Element>) -> Option<bool> {
    input = input.trim();
    let name = ident(&mut input)?;
    let actual = el.and_then(|e| e.attr(&name));
    input = input.trim_start();
    if input.is_empty() {
        return Some(actual.is_some());
    }
    let op = ["~=", "|=", "^=", "$=", "*=", "="]
        .into_iter()
        .find(|op| input.starts_with(op))?;
    input = input[op.len()..].trim_start();
    let mut expected = if let Some(q @ ('"' | '\'')) = input.chars().next() {
        input = &input[1..];
        let mut out = String::new();
        loop {
            let c = input.chars().next()?;
            input = &input[c.len_utf8()..];
            if c == q {
                break;
            }
            if c == '\\' {
                let c = input.chars().next()?;
                input = &input[c.len_utf8()..];
                out.push(c)
            } else {
                out.push(c)
            }
        }
        out
    } else {
        ident(&mut input)?
    };
    let insensitive = match input.trim().to_ascii_lowercase().as_str() {
        "i" => true,
        "s" => false,
        "" => matches!(
            name.to_ascii_lowercase().as_str(),
            "type" | "rel" | "lang" | "dir" | "method"
        ),
        _ => return None,
    };
    let Some(value) = actual else {
        return Some(false);
    };
    let lower;
    let value = if insensitive {
        lower = value.to_ascii_lowercase();
        expected.make_ascii_lowercase();
        lower.as_str()
    } else {
        value
    };
    let needle = expected.as_str();
    Some(match op {
        "=" => value == needle,
        "|=" => {
            value == needle
                || value
                    .strip_prefix(needle)
                    .is_some_and(|s| s.starts_with('-'))
        }
        _ if needle.is_empty() => false,
        "~=" => value.split_ascii_whitespace().any(|part| part == needle),
        "^=" => value.starts_with(needle),
        "$=" => value.ends_with(needle),
        "*=" => value.contains(needle),
        _ => false,
    })
}

fn nth(index: usize, rule: &str) -> bool {
    let expr = rule
        .split_ascii_whitespace()
        .collect::<String>()
        .to_ascii_lowercase();
    let n = index as i64;
    match expr.as_str() {
        "odd" => n % 2 == 1,
        "even" => n % 2 == 0,
        _ => {
            let Some((a, b)) = expr.split_once('n') else {
                return expr.parse::<usize>() == Ok(index);
            };
            let step = match a {
                "-" => -1,
                "" | "+" => 1,
                _ => match a.parse::<i32>() {
                    Ok(x) => x as i64,
                    Err(_) => return false,
                },
            };
            let start = if b.is_empty() {
                0
            } else {
                match b.parse::<i32>() {
                    Ok(x) => x as i64,
                    Err(_) => return false,
                }
            };
            let delta = n - start;
            delta == 0 || (step != 0 && delta % step == 0 && delta / step >= 0)
        }
    }
}

fn pseudo(path: &[&Element], name: &str, arg: Option<&str>) -> bool {
    let Some((&el, ancestors)) = path.split_last() else {
        return false;
    };
    let parent = ancestors.last();
    let positional = matches!(
        name,
        "nth-child" | "nth-of-type" | "nth-last-child" | "nth-last-of-type"
    );
    if positional != arg.is_some() {
        return false;
    }
    match name {
        "root" => el.tag == "html" && parent.is_none_or(|p| p.tag == "#document"),
        "link" | "any-link" => matches!(el.tag.as_str(), "a" | "area") && el.attr("href").is_some(),
        "empty" => el.children.is_empty(),
        "checked" => el.attr("checked").is_some() || el.attr("selected").is_some(),
        "enabled" | "disabled" => {
            matches!(
                el.tag.as_str(),
                "input" | "textarea" | "select" | "button" | "option" | "fieldset"
            ) && (el.attr("disabled").is_some() == (name == "disabled"))
        }
        "first-child" | "first-of-type" | "last-child" | "last-of-type" | "only-child"
        | "only-of-type" | "nth-child" | "nth-of-type" | "nth-last-child" | "nth-last-of-type" => {
            let Some(parent) = parent else { return false };
            let mut index = 0;
            let mut count = 0;
            for child in &parent.children {
                if let Node::Element(e) = child {
                    if name.ends_with("of-type") && e.tag != el.tag {
                        continue;
                    }
                    count += 1;
                    if std::ptr::eq(e, el) {
                        index = count
                    }
                }
            }
            if index == 0 {
                return false;
            }
            if let Some(rule) = arg {
                nth(
                    if name.starts_with("nth-last-") {
                        count + 1 - index
                    } else {
                        index
                    },
                    rule,
                )
            } else if name.starts_with("first") {
                index == 1
            } else if name.starts_with("last") {
                index == count
            } else {
                count == 1
            }
        }
        _ => false,
    }
}

// Use the same scanner for specificity and matching so punctuation in quoted
// attribute values cannot be miscounted as classes or IDs.
fn compound(
    mut s: &str,
    path: &[&Element],
    depth: u8,
    budget: &mut usize,
) -> Option<(bool, Weight)> {
    if s.is_empty() || depth > 10 {
        return None;
    }
    let el = path.last().copied();
    let mut hit = true;
    let mut weight = (0, 0, 0);
    if let Some(rest) = s.strip_prefix('*') {
        s = rest
    } else if !s.starts_with(['.', '#', '[', ':']) {
        let tag = ident(&mut s)?;
        weight.2 = 1;
        hit = el.is_some_and(|e| tag.eq_ignore_ascii_case(&e.tag));
    }
    while !s.is_empty() {
        if !hit && el.is_some() {
            return Some((false, weight));
        }
        let marker = s.chars().next()?;
        s = &s[marker.len_utf8()..];
        match marker {
            '.' => {
                let class = ident(&mut s)?;
                weight.1 += 1;
                hit &= el.is_some_and(|e| e.class(&class));
            }
            '#' => {
                let id = ident(&mut s)?;
                weight.0 += 1;
                hit &= el.is_some_and(|e| e.attr("id") == Some(&id));
            }
            '[' => {
                hit &= attribute(group(&mut s, ']')?, el)?;
                weight.1 += 1
            }
            ':' => {
                let name = ident(&mut s)?.to_ascii_lowercase();
                let arg = if let Some(rest) = s.strip_prefix('(') {
                    s = rest;
                    Some(group(&mut s, ')')?)
                } else {
                    None
                };
                if matches!(name.as_str(), "is" | "not" | "where") {
                    let mut any = false;
                    let mut strongest = (0, 0, 0);
                    for choice in css_values::split(arg?, ',') {
                        let parts = tokens(choice)?;
                        if el.is_some() {
                            any |= test(path, &parts, depth + 1, budget)?;
                            if any {
                                break;
                            }
                        } else if name != "where" {
                            strongest = strongest.max(specificity(&parts, depth + 1, budget)?);
                        }
                    }
                    weight.0 += strongest.0;
                    weight.1 += strongest.1;
                    weight.2 += strongest.2;
                    hit &= any != (name == "not");
                } else {
                    weight.1 += 1;
                    hit &= pseudo(path, &name, arg);
                }
            }
            _ => return None,
        }
    }
    Some((hit, weight))
}

fn specificity(parts: &[String], depth: u8, budget: &mut usize) -> Option<Weight> {
    let mut sum = (0, 0, 0);
    for s in parts.iter().filter(|s| s.as_str() != ">") {
        *budget = budget.checked_sub(1)?;
        let (_, w) = compound(s, &[], depth, budget)?;
        sum.0 += w.0;
        sum.1 += w.1;
        sum.2 += w.2;
    }
    Some(sum)
}

fn test(path: &[&Element], parts: &[String], depth: u8, budget: &mut usize) -> Option<bool> {
    if depth > 10 || parts.len() > 64 {
        return None;
    }
    if path.is_empty() {
        return Some(false);
    }
    *budget = budget.checked_sub(1)?;
    let (last, rest) = parts.split_last()?;
    if !compound(last, path, depth, budget)?.0 {
        return Some(false);
    }
    if rest.is_empty() {
        return Some(true);
    }
    if rest.last()?.as_str() == ">" {
        return test(
            &path[..path.len() - 1],
            &rest[..rest.len() - 1],
            depth,
            budget,
        );
    }
    for end in (1..path.len()).rev() {
        if test(&path[..end], rest, depth, budget)? {
            return Some(true);
        }
    }
    Some(false)
}

pub(super) fn selectors(input: &str) -> Option<Vec<Vec<String>>> {
    if input.len() > 8192 {
        return None;
    }
    css_values::split(input, ',')
        .into_iter()
        .map(|s| {
            let parts = tokens(s)?;
            specificity(&parts, 0, &mut 2048)?;
            Some(parts)
        })
        .collect()
}

pub(super) fn matches(path: &[&Element], selector: &[String]) -> bool {
    test(path, selector, 0, &mut 2048).unwrap_or(false)
}

fn feature(query: &str, vp: Viewport) -> bool {
    let query = query.trim();
    let (key, op, value) = if let Some((key, value)) = query.split_once(':') {
        let key = key.trim();
        let value = value.trim();
        match (key, value) {
            ("orientation", "landscape") => return vp.0 > vp.1,
            ("orientation", "portrait") => return vp.1 >= vp.0,
            ("prefers-color-scheme", "light")
            | ("prefers-reduced-motion", "no-preference")
            | ("hover" | "any-hover", "hover")
            | ("pointer" | "any-pointer", "fine") => return true,
            _ => {}
        }
        if let Some(key) = key.strip_prefix("min-") {
            (key, ">=", value)
        } else if let Some(key) = key.strip_prefix("max-") {
            (key, "<=", value)
        } else {
            (key, "=", value)
        }
    } else if let Some((a, op, b)) = [">=", "<=", ">", "<", "="]
        .into_iter()
        .find_map(|op| query.split_once(op).map(|(a, b)| (a.trim(), op, b.trim())))
    {
        (a, op, b)
    } else {
        return matches!(
            query,
            "color" | "hover" | "any-hover" | "pointer" | "any-pointer" | "width" | "height"
        );
    };
    let actual = match key {
        "width" | "device-width" => vp.0,
        "height" | "device-height" => vp.1,
        _ => return false,
    };
    let Some(limit) = css_values::length(value, 16., 16., actual, vp) else {
        return false;
    };
    match op {
        ">=" => actual >= limit,
        "<=" => actual <= limit,
        ">" => actual > limit,
        "<" => actual < limit,
        _ => actual == limit,
    }
}

fn media(query: &str, vp: Viewport) -> bool {
    css_values::split(query, ',').iter().any(|q| {
        let mut q = q.trim();
        let negate = q.starts_with("not ");
        q = q
            .strip_prefix("only ")
            .or_else(|| q.strip_prefix("not "))
            .unwrap_or(q)
            .trim_start();
        let mut matched = true;
        let mut first = true;
        while !q.is_empty() {
            if !first {
                let Some(rest) = q.strip_prefix("and") else {
                    return false;
                };
                q = rest.trim_start();
            }
            if let Some(rest) = q.strip_prefix('(') {
                q = rest;
                let Some(expr) = group(&mut q, ')') else {
                    return false;
                };
                matched &= feature(expr, vp);
            } else if first {
                let Some(name) = ident(&mut q) else {
                    return false;
                };
                matched &= matches!(name.as_str(), "screen" | "all");
            } else {
                return false;
            }
            q = q.trim_start();
            first = false;
        }
        !first && matched != negate
    })
}

fn strip_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut quote = None;
    let mut chars = css.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            out.push(c);
            if let Some(escaped) = chars.next() {
                out.push(escaped)
            }
            continue;
        }
        if let Some(q) = quote {
            if q == c {
                quote = None
            }
        } else if matches!(c, '"' | '\'') {
            quote = Some(c);
        } else if c == '/' && chars.next_if_eq(&'*').is_some() {
            while let Some(c) = chars.next() {
                if c == '*' && chars.next_if_eq(&'/').is_some() {
                    break;
                }
            }
            continue;
        }
        out.push(c)
    }
    out
}

fn rules(mut rest: &str, vp: Viewport, depth: u8, out: &mut Vec<Rule>, budget: &mut usize) {
    if depth > 16 {
        return;
    }
    while !rest.is_empty() {
        let open = boundary(rest, |c| matches!(c, '{' | ';'));
        if open == rest.len() {
            break;
        }
        if rest.as_bytes()[open] == b';' {
            rest = &rest[open + 1..];
            continue;
        }
        let Some(close) = find_close_brace(rest, open) else {
            break;
        };
        let head = rest[..open].trim();
        let body = &rest[open + 1..close];
        rest = &rest[close + 1..];
        if head.starts_with('@') {
            let header = head.to_ascii_lowercase();
            if header.starts_with("@layer")
                || header.strip_prefix("@media").is_some_and(|q| media(q, vp))
            {
                rules(body, vp, depth + 1, out, budget)
            }
            continue;
        }
        let declarations = parse_decls(body);
        if declarations.is_empty() {
            continue;
        }
        for part in css_values::split(head, ',') {
            if part.len() > 8192 {
                continue;
            }
            let Some(selector) = tokens(part) else {
                continue;
            };
            let Some(specificity) = specificity(&selector, 0, &mut 2048) else {
                continue;
            };
            // Each selector owns a copy of the declaration block in Rule.
            let cost = body.len()
                + part.len()
                + declarations.len() * std::mem::size_of::<(String, String, bool)>();
            if cost > *budget || out.len() >= 32768 {
                return;
            }
            *budget -= cost;
            out.push(Rule {
                selector,
                declarations: declarations.clone(),
                specificity,
            });
        }
    }
}

pub(super) fn stylesheet(css: &str, viewport: Viewport) -> Vec<Rule> {
    let mut out = Vec::new();
    rules(
        &strip_comments(css),
        viewport,
        0,
        &mut out,
        &mut (32 * 1024 * 1024),
    );
    out.sort_by_key(|r| r.specificity);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(tag: &str, attrs: &[(&str, &str)]) -> Element {
        Element {
            tag: tag.to_owned(),
            attrs: attrs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            handle: None,
            children: vec![],
        }
    }

    #[test]
    fn selector_path_and_attributes() {
        let html = node("html", &[]);
        let body = node("body", &[("class", "home")]);
        let link = node(
            "a",
            &[
                ("id", "logo"),
                ("class", "icon active"),
                ("href", "/Search?q=1"),
                ("aria-label", "A > B, C"),
                ("lang", "en-US"),
            ],
        );
        let path = [&html, &body, &link];
        for s in [
            ":root .home>a:link:not(.off, #other)",
            r#"body [aria-label="A > B, C"][lang|=en]"#,
            r#"[href^="/search" i][class~=icon][href$="1"][href*="q="]"#,
            "a#logo.active:is(.icon,.off)",
        ] {
            assert!(matches(&path, &tokens(s).unwrap()), "{s}");
        }
        for s in [
            "html>a",
            ":not(body a)",
            ":root",
            "a:hover",
            "[href^='/search' s]",
            "[missing]",
            "[class*= '']",
        ] {
            assert!(!matches(&path, &tokens(s).unwrap()), "{s}");
        }
    }

    #[test]
    fn positional_pseudos_use_element_indices() {
        let mut parent = node("div", &[]);
        parent.children = vec![
            Node::Element(node("i", &[])),
            Node::Text(" ".into()),
            Node::Element(node("b", &[])),
        ];
        let Node::Element(b) = &parent.children[2] else {
            unreachable!()
        };
        assert!(matches(
            &[&parent, b],
            &tokens("b:nth-child(2n):first-of-type:last-child").unwrap()
        ));
        assert!(!matches(
            &[&parent, b],
            &tokens("b:nth-child(odd)").unwrap()
        ));
    }

    #[test]
    fn stable_cascade_and_media_queries() {
        let css = r#"@charset "UTF-8"; /* comment */ #main{color:red}
            @media print {p{display:none}}
            @media only screen and (min-width:40em) and (orientation:landscape) {
                @layer foo { p:is(#id,.x), [title='.#,'] {color:green} }
            }
            @media (width < 640px), print { .small {color:yellow} }
            :where(#id){color:black}
            .last {content:"/*literal*/"}"#;
        let wide = stylesheet(css, (1024., 768.));
        assert_eq!(
            wide.iter().map(|r| r.specificity).collect::<Vec<_>>(),
            vec![(0, 0, 0), (0, 1, 0), (0, 1, 0), (1, 0, 0), (1, 0, 1)]
        );
        assert_eq!(wide[1].declarations[0].1, "green");
        assert_eq!(wide[2].declarations[0].1, r#""/*literal*/""#);
        let narrow = stylesheet(css, (410., 850.));
        assert_eq!(narrow.len(), 4);
        assert_eq!(narrow[1].declarations[0].1, "yellow");
    }
}
