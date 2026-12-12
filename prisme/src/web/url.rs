//! Adresses : saisie → URL, affichage du domaine, encodage des recherches.

/// Transforme ce que l'utilisateur tape en adresse : URL complète, domaine nu
/// (« lemonde.fr ») ou recherche Google.
pub fn resolve(input: &str) -> String {
    let s = input.trim();
    if s.is_empty() {
        return String::new();
    }
    let lower = s.to_lowercase();
    let schemes = ["http://", "https://", "about:", "file:", "data:", "javascript:", "intent:", "chrome:"];
    if schemes.iter().any(|p| lower.starts_with(p)) {
        return s.to_string();
    }
    let looks_like_host = !s.contains(char::is_whitespace)
        && (lower.starts_with("localhost") || (s.contains('.') && !s.ends_with('.') && !s.starts_with('.')));
    if looks_like_host {
        format!("https://{s}")
    } else {
        format!("https://www.google.com/search?q={}", encode(s))
    }
}

/// Encodage « application/x-www-form-urlencoded » d'une requête.
pub fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Domaine affiché dans la barre : « www.lemonde.fr/xyz » → « lemonde.fr ».
pub fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    let host = host.split(':').next().unwrap_or(host);
    host.strip_prefix("www.").unwrap_or(host).to_string()
}

/// Requête Google contenue dans l'URL, s'il y en a une (pour la réafficher).
pub fn google_query(url: &str) -> Option<String> {
    let h = host(url);
    if !h.starts_with("google.") || !url.contains("/search") {
        return None;
    }
    let q = url.split(['?', '&']).find_map(|p| p.strip_prefix("q="))?;
    Some(decode(q))
}

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                let hex = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok());
                match hex {
                    Some(v) => {
                        out.push(v);
                        i += 2;
                    }
                    None => out.push(b'%'),
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saisies() {
        assert_eq!(resolve("lemonde.fr"), "https://lemonde.fr");
        assert_eq!(resolve("https://a.b/c"), "https://a.b/c");
        assert_eq!(resolve("météo paris"), "https://www.google.com/search?q=m%C3%A9t%C3%A9o+paris");
        assert_eq!(resolve("rust"), "https://www.google.com/search?q=rust");
    }

    #[test]
    fn domaines() {
        assert_eq!(host("https://www.lemonde.fr/a/b?x=1"), "lemonde.fr");
        assert_eq!(host("http://user@site.com:8080/"), "site.com");
    }

    #[test]
    fn requete_google() {
        let u = resolve("météo paris");
        assert_eq!(google_query(&u).as_deref(), Some("météo paris"));
    }
}
