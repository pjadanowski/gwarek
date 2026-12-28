//! Poprawki rozpoznanego tekstu: dźwięki namysłu, powtórzenia, komendy i słownik.
//! Same reguły, bez modelu, więc trwają ułamek milisekundy.
use crate::settings::{Style, Word};

#[derive(Clone, Default)]
struct Token {
    /// Ile nowych linii przed słowem.
    breaks: usize,
    lead: String,
    core: String,
    trail: String,
}

impl Token {
    fn parse(word: &str) -> Self {
        let Some(start) = word.find(char::is_alphanumeric) else {
            return Self { core: word.into(), ..Default::default() };
        };
        let end = word.rfind(char::is_alphanumeric).map_or(word.len(), |i| i + word[i..].chars().next().map_or(0, char::len_utf8));
        Self { breaks: 0, lead: word[..start].into(), core: word[start..end].into(), trail: word[end..].into() }
    }

    fn low(&self) -> String {
        self.core.to_lowercase()
    }

    fn ends_sentence(&self) -> bool {
        self.trail.contains(['.', '?', '!', '…'])
    }

    fn capitalize(&mut self) {
        let mut c = self.core.chars();
        if let Some(first) = c.next() {
            self.core = first.to_uppercase().chain(c).collect();
        }
    }
}

pub fn clean(text: &str, style: &Style, words: &[Word]) -> String {
    let mut t: Vec<Token> = text.split_whitespace().map(Token::parse).collect();
    if style.fillers {
        t = drop_fillers(t);
    }
    if style.repeats {
        t = drop_repeats(t);
    }
    let mut tail = 0;
    if style.commands {
        (t, tail) = run_commands(t);
    }
    t = apply_words(t, words);
    let mut out = String::new();
    for (i, w) in t.iter().enumerate() {
        match w.breaks {
            0 if i == 0 => {}
            0 => out.push(' '),
            n => out.push_str(&"\n".repeat(n)),
        }
        out.push_str(&w.lead);
        out.push_str(&w.core);
        out.push_str(&w.trail);
    }
    if style.no_final_dot && out.ends_with('.') && !out.ends_with("..") {
        out.pop();
    }
    if !out.is_empty() {
        out.push_str(&"\n".repeat(tail));
    }
    out
}

fn is_filler(w: &Token) -> bool {
    let low = w.low();
    let n = low.chars().count();
    let all = |c: char| low.chars().all(|x| x == c);
    // „mm” to milimetry, a „EE” może być skrótem.
    let shouted = n == 2 && w.core.chars().all(char::is_uppercase);
    !shouted && ((n >= 2 && (all('y') || all('e'))) || (n >= 3 && (all('m') || low.strip_prefix('h').is_some_and(|r| r.chars().all(|c| c == 'm')))))
}

fn drop_fillers(tokens: Vec<Token>) -> Vec<Token> {
    let mut out: Vec<Token> = Vec::new();
    let mut capital = false;
    for mut w in tokens {
        if is_filler(&w) {
            capital |= out.last().is_none_or(Token::ends_sentence);
            if let Some(p) = out.last_mut() {
                if w.ends_sentence() && !p.ends_sentence() {
                    p.trail = w.trail;
                }
            }
            continue;
        }
        if std::mem::take(&mut capital) {
            w.capitalize();
        }
        out.push(w);
    }
    out
}

/// Cyfry i liczby powtarza się celowo, np. w numerze telefonu.
fn is_number(low: &str) -> bool {
    const DIGITS: [&str; 11] = ["zero", "jeden", "dwa", "trzy", "cztery", "pięć", "sześć", "siedem", "osiem", "dziewięć", "dziesięć"];
    low.contains(|c: char| c.is_ascii_digit()) || DIGITS.contains(&low) || low.ends_with("dzieścia") || low.ends_with("dzieści") || low.ends_with("dziesiąt")
}

fn drop_repeats(tokens: Vec<Token>) -> Vec<Token> {
    let mut out: Vec<Token> = Vec::new();
    for w in tokens {
        if let Some(p) = out.last_mut() {
            let same = p.trail.is_empty() && w.lead.is_empty() && p.low() == w.low();
            if same && p.core.contains(char::is_alphabetic) && !is_number(&p.low()) {
                p.trail = w.trail;
                continue;
            }
        }
        out.push(w);
    }
    out
}

/// „Nowa linia” i „nowy akapit”. Druga wartość: nowe linie na samym końcu.
fn run_commands(tokens: Vec<Token>) -> (Vec<Token>, usize) {
    let mut out: Vec<Token> = Vec::new();
    let mut breaks = 0;
    let mut it = tokens.into_iter().peekable();
    while let Some(mut w) = it.next() {
        let next = it.peek().map(Token::low).unwrap_or_default();
        let command = match (w.low().as_str(), next.as_str()) {
            ("nowa", "linia") | ("nową", "linię") | ("nowy", "wiersz") => 1,
            ("nowy", "akapit") => 2,
            _ => 0,
        };
        if command > 0 && w.trail.is_empty() {
            it.next();
            breaks += command;
            if let Some(p) = out.last_mut() {
                p.trail = p.trail.trim_end_matches(',').into();
            }
            continue;
        }
        if breaks > 0 {
            w.breaks = if out.is_empty() { 0 } else { breaks };
            w.capitalize();
            breaks = 0;
        }
        out.push(w);
    }
    (out, breaks)
}

fn apply_words(tokens: Vec<Token>, words: &[Word]) -> Vec<Token> {
    let mut rules: Vec<(Vec<String>, &str)> = words
        .iter()
        .map(|w| (w.from.to_lowercase().split_whitespace().map(str::to_owned).collect(), w.to.trim()))
        .filter(|(from, to): &(Vec<String>, &str)| !from.is_empty() && !to.is_empty())
        .collect();
    if rules.is_empty() {
        return tokens;
    }
    rules.sort_by_key(|(from, _)| std::cmp::Reverse(from.len())); // dłuższe wyrażenie wygrywa
    let mut out = Vec::new();
    let mut i = 0;
    'next: while i < tokens.len() {
        for (from, to) in &rules {
            let Some(part) = tokens.get(i..i + from.len()) else { continue };
            let last = part.len() - 1;
            let whole = |t: &Token| format!("{}{}{}", t.lead, t.core, t.trail).to_lowercase();
            let hit = part.iter().zip(from).enumerate().all(|(k, (t, f))| {
                let inside = (k == 0 || (t.lead.is_empty() && t.breaks == 0)) && (k == last || t.trail.is_empty());
                (inside && t.low() == *f) || whole(t) == *f
            });
            if hit {
                let exact = |t: &Token, f: &String| t.low() != *f;
                let (a, b) = (&part[0], &part[last]);
                out.push(Token {
                    breaks: a.breaks,
                    lead: if exact(a, &from[0]) { String::new() } else { a.lead.clone() },
                    core: (*to).to_owned(),
                    trail: if exact(b, &from[last]) { String::new() } else { b.trail.clone() },
                });
                i += from.len();
                continue 'next;
            }
        }
        out.push(tokens[i].clone());
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str) -> String {
        let w = |from: &str, to: &str| Word { from: from.into(), to: to.into() };
        let words = [w("gołnome", "GNOME"), w("profi linker", "Profilinker"), w("linker", "Linker!"), w("c++", "C++"), w("pe er", "PR"), w(" ", "x")];
        clean(text, &Style::default(), &words)
    }

    #[test]
    fn removes_fillers_and_keeps_sentences_whole() {
        assert_eq!(run("Yyy, cześć, wyślę to jutro."), "Cześć, wyślę to jutro.");
        assert_eq!(run("Wyślę, eee, jutro."), "Wyślę, jutro.");
        assert_eq!(run("Wyślę jutro, yyy. Pa."), "Wyślę jutro. Pa.");
        assert_eq!(run("Hmm. Dobrze."), "Dobrze.");
        assert_eq!(run("Yyy."), "");
        assert_eq!(run("Deska ma 20 mm grubości, a EE to skrót i e też."), "Deska ma 20 mm grubości, a EE to skrót i e też.");
    }

    #[test]
    fn removes_stutter_but_not_numbers_or_emphasis_with_comma() {
        assert_eq!(run("Wyślę to to jutro jutro."), "Wyślę to jutro.");
        assert_eq!(run("Nie, nie teraz."), "Nie, nie teraz.");
        assert_eq!(run("Numer to dwa dwa pięć 5 5 dwadzieścia dwadzieścia."), "Numer to dwa dwa pięć 5 5 dwadzieścia dwadzieścia.");
        assert_eq!(run("Tak - - nie"), "Tak - - nie");
    }

    #[test]
    fn runs_line_commands() {
        assert_eq!(run("Cześć, nowa linia, wyślę jutro. Nowy akapit. pozdrawiam"), "Cześć\nWyślę jutro.\n\nPozdrawiam");
        assert_eq!(run("Nowa linia tekst"), "Tekst");
        assert_eq!(run("Koniec. Nowa linia."), "Koniec.\n");
        assert_eq!(run("Mam nowy samochód."), "Mam nowy samochód.");
    }

    #[test]
    fn applies_dictionary() {
        assert_eq!(run("Gołnome, profi linker. Sam linker (profi linker)?"), "GNOME, Profilinker. Sam Linker! (Profilinker)?");
        assert_eq!(run("Piszę w C++. I w c też, pe er."), "Piszę w C++. I w c też, PR.");
        assert_eq!(run("profi, linker"), "profi, Linker!");
        assert_eq!(run("profi"), "profi");
    }

    #[test]
    fn everything_off_changes_nothing_and_dot_can_go() {
        let off = Style { fillers: false, repeats: false, commands: false, no_final_dot: false };
        let text = "Yyy to to nowa linia, „żółć”... Pa.";
        assert_eq!(clean(text, &off, &[]), text);
        let dot = Style { no_final_dot: true, ..off };
        assert_eq!(clean("Będę o 10.", &dot, &[]), "Będę o 10");
        assert_eq!(clean("No...", &dot, &[]), "No...");
    }
}
