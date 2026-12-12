//! Dictionnaire français pour les suggestions du clavier.
//!
//! 22 000 mots classés par fréquence (liste FrequencyWords, sous-titres 2018).
//! Recherche : préfixe sans tenir compte des accents (« ete » → « été »),
//! puis, à défaut, mots à une faute de frappe près.

use crate::util::fold;
use std::sync::OnceLock;

const MOTS: &str = include_str!("../../assets/fr_mots.txt");

struct Dict {
    /// (mot, forme repliée), du plus fréquent au plus rare.
    words: Vec<(&'static str, String)>,
}

fn dict() -> &'static Dict {
    static D: OnceLock<Dict> = OnceLock::new();
    D.get_or_init(|| Dict {
        words: MOTS.lines().filter(|l| !l.is_empty()).map(|w| (w, fold(w))).collect(),
    })
}

/// Vrai si `a` et `b` sont à une seule opération (ajout, retrait, remplacement,
/// inversion de deux lettres voisines) l'un de l'autre.
fn one_edit(a: &[char], b: &[char]) -> bool {
    let (la, lb) = (a.len(), b.len());
    if la.abs_diff(lb) > 1 {
        return false;
    }
    let p = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    if la == lb {
        if p == la {
            return false;
        }
        // Remplacement, ou inversion de deux lettres.
        a[p + 1..] == b[p + 1..] || (p + 1 < la && a[p] == b[p + 1] && a[p + 1] == b[p] && a[p + 2..] == b[p + 2..])
    } else if la > lb {
        a[p + 1..] == b[p..]
    } else {
        a[p..] == b[p + 1..]
    }
}

/// Met `w` à la casse de `like` : « Bonjour » si `like` commence par une
/// majuscule, « BONJOUR » s'il est entièrement en capitales.
pub fn match_case(w: &str, like: &str) -> String {
    let letters: Vec<char> = like.chars().filter(|c| c.is_alphabetic()).collect();
    let all_caps = letters.len() > 1 && letters.iter().all(|c| c.is_uppercase());
    if all_caps {
        return w.to_uppercase();
    }
    match like.chars().next() {
        Some(c) if c.is_uppercase() => {
            let mut it = w.chars();
            it.next().map(|f| f.to_uppercase().chain(it).collect()).unwrap_or_default()
        }
        _ => w.to_string(),
    }
}

/// Jusqu'à `n` suggestions pour le mot en cours de frappe `word`.
pub fn suggest(word: &str, n: usize) -> Vec<String> {
    let fw = fold(word);
    if fw.is_empty() {
        return vec![];
    }
    let lower = word.to_lowercase();
    let d = dict();
    let mut out: Vec<&'static str> = Vec::with_capacity(n);
    // 1. Même début (accents ignorés), du plus fréquent au plus rare.
    for (w, f) in &d.words {
        if f.starts_with(&fw) && *w != lower {
            out.push(w);
            if out.len() >= n {
                break;
            }
        }
    }
    // 2. Fautes de frappe : une lettre en trop, en moins, fausse ou inversée.
    if out.len() < n && fw.chars().count() >= 3 {
        let a: Vec<char> = fw.chars().collect();
        for (w, f) in &d.words {
            if out.len() >= n {
                break;
            }
            if f.len().abs_diff(fw.len()) > 2 || out.contains(w) || *w == lower {
                continue;
            }
            let b: Vec<char> = f.chars().collect();
            if one_edit(&a, &b) {
                out.push(w);
            }
        }
    }
    out.into_iter().map(|w| match_case(w, word)).collect()
}

/// Vrai si le mot est connu du dictionnaire (accents compris).
pub fn known(word: &str) -> bool {
    let lower = word.to_lowercase();
    dict().words.iter().any(|(w, _)| *w == lower)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixe_sans_accents() {
        let s = suggest("ete", 3);
        assert!(s.iter().any(|w| w == "été"), "{s:?}");
    }

    #[test]
    fn faute_de_frappe() {
        let s = suggest("bonjoru", 3);
        assert!(s.iter().any(|w| w == "bonjour"), "{s:?}");
    }

    #[test]
    fn casse() {
        assert_eq!(match_case("été", "Et"), "Été");
        assert_eq!(match_case("bonjour", "BON"), "BONJOUR");
    }

    #[test]
    fn une_operation() {
        let c = |s: &str| s.chars().collect::<Vec<_>>();
        assert!(one_edit(&c("chat"), &c("chta")));
        assert!(one_edit(&c("chat"), &c("chats")));
        assert!(one_edit(&c("chat"), &c("cht")));
        assert!(!one_edit(&c("chat"), &c("chien")));
    }
}
