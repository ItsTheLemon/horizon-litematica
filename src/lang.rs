//! `StringUtils.translate` over the mod's own language files.
use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

use crate::malilib::json::Json;

type Map = HashMap<String, String>;

fn parse(text: &str) -> Map {
    match Json::parse(text) {
        Some(Json::Obj(v)) => v.into_iter().filter_map(|(k, v)| if let Json::Str(s) = v { Some((k, s)) } else { None }).collect(),
        _ => Map::new(),
    }
}

fn english() -> &'static Map {
    static M: OnceLock<Map> = OnceLock::new();
    M.get_or_init(|| parse(include!("lang/en_us.rs")))
}

static OTHER: RwLock<Option<(String, Map)>> = RwLock::new(None);

macro_rules! files {
    ($($code:literal),*) => {
        fn file(code: &str) -> Option<&'static str> {
            match code {
                $($code => Some(include!(concat!("lang/", $code, ".rs"))),)*
                _ => None,
            }
        }
    };
}
files!("es_es", "fr_fr", "it_it", "ja_jp", "ko_kr", "lzh", "nl_nl", "pt_br", "ru_ru", "sv_se", "tr_tr", "uk_ua", "zh_cn", "zh_tw");

/// `translationLanguage`, or the game's language.
pub fn set(code: &str) {
    if OTHER.read().unwrap().as_ref().map_or("en_us", |o| &o.0) == code {
        return;
    }
    *OTHER.write().unwrap() = file(code).map(|t| (code.to_string(), parse(t)));
}

pub fn has(key: &str) -> bool {
    english().contains_key(key)
}

pub fn raw(key: &str) -> String {
    if let Some((_, m)) = OTHER.read().unwrap().as_ref()
        && let Some(s) = m.get(key)
    {
        return s.clone();
    }
    english().get(key).cloned().unwrap_or_else(|| key.to_string())
}

/// The text with Java's `%s`, `%d`, `%1$s`, `%.2f` and `%%` filled in.
pub fn tr(key: &str, args: &[&dyn std::fmt::Display]) -> String {
    format(&raw(key), args)
}

pub fn format(text: &str, args: &[&dyn std::fmt::Display]) -> String {
    let b: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() + 16);
    let (mut i, mut next) = (0, 0);
    while i < b.len() {
        if b[i] != '%' {
            out.push(b[i]);
            i += 1;
            continue;
        }
        let start = i;
        i += 1;
        if b.get(i) == Some(&'%') {
            out.push('%');
            i += 1;
            continue;
        }
        let mut spec = String::new();
        while i < b.len() && !b[i].is_ascii_alphabetic() {
            spec.push(b[i]);
            i += 1;
        }
        let Some(&conv) = b.get(i) else {
            out.extend(&b[start..]);
            break;
        };
        i += 1;
        let (index, flags) = match spec.split_once('$') {
            Some((n, f)) => (n.parse::<usize>().unwrap_or(1).saturating_sub(1), f.to_string()),
            None => {
                next += 1;
                (next - 1, spec)
            }
        };
        let Some(arg) = args.get(index) else {
            out.extend(&b[start..i]);
            continue;
        };
        let mut s = match (conv, flags.split_once('.')) {
            ('f', Some((_, p))) => format!("{:.*}", p.parse().unwrap_or(6), arg.to_string().parse::<f64>().unwrap_or(0.0)),
            ('f', None) => format!("{:.6}", arg.to_string().parse::<f64>().unwrap_or(0.0)),
            _ => arg.to_string(),
        };
        let width = flags.split('.').next().unwrap_or("");
        let left = width.starts_with('-');
        let zero = width.starts_with('0');
        if let Ok(n) = width.trim_start_matches(['-', '0']).parse::<usize>() {
            let pad = n.saturating_sub(s.chars().count());
            s = if left {
                s + &" ".repeat(pad)
            } else {
                (if zero { "0" } else { " " }).repeat(pad) + &s
            };
        }
        out.push_str(&s);
    }
    out
}

/// `tr!("key", a, b)`.
#[macro_export]
macro_rules! tr {
    ($key:expr $(, $arg:expr)* $(,)?) => { $crate::lang::tr($key, &[$(&$arg as &dyn std::fmt::Display),*]) };
}
