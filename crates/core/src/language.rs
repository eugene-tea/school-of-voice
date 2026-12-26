//! The languages a person can practise.
//!
//! A language is part of what a number means: "die" said well in German is not "die" said
//! well in English, and an engine's scale in one language was not measured in another. So
//! everything scored or kept names its language beside its engine ([`Scoring`]), down to the
//! rows of the history and its copy, and nothing of one language is ever counted into
//! another.
//!
//! The list is the languages the first engine scores as it is installed, for which a word
//! is what stands between two spaces and has one form to count (the report counts words),
//! and in which the engine takes a fluent voice's single words: a practice try is one word.

use serde::{Deserialize, Serialize};

use crate::engine::ScorerKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize)]
pub enum Language {
    #[default]
    #[serde(rename = "en")]
    English,
    #[serde(rename = "es")]
    Spanish,
    #[serde(rename = "fr")]
    French,
    #[serde(rename = "de")]
    German,
    #[serde(rename = "it")]
    Italian,
    #[serde(rename = "pt")]
    Portuguese,
    #[serde(rename = "ru")]
    Russian,
}

impl Language {
    pub const ALL: [Language; 7] = [
        Language::English,
        Language::Spanish,
        Language::French,
        Language::German,
        Language::Italian,
        Language::Portuguese,
        Language::Russian,
    ];

    /// The code everything of the language is stored under, and the one the transcriber
    /// and the engines know it by (ISO 639-1).
    pub fn id(self) -> &'static str {
        match self {
            Language::English => "en",
            Language::Spanish => "es",
            Language::French => "fr",
            Language::German => "de",
            Language::Italian => "it",
            Language::Portuguese => "pt",
            Language::Russian => "ru",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|language| language.id() == id)
    }

    pub fn name(self) -> &'static str {
        match self {
            Language::English => "English",
            Language::Spanish => "Spanish",
            Language::French => "French",
            Language::German => "German",
            Language::Italian => "Italian",
            Language::Portuguese => "Portuguese",
            Language::Russian => "Russian",
        }
    }

    /// The variety a voice that models a word should speak (BCP 47): the one the first
    /// engine's scores were measured against.
    pub fn locale(self) -> &'static str {
        match self {
            Language::English => "en-US",
            Language::Spanish => "es-ES",
            Language::French => "fr-FR",
            Language::German => "de-DE",
            Language::Italian => "it-IT",
            Language::Portuguese => "pt-BR",
            Language::Russian => "ru-RU",
        }
    }

    /// The small words of grammar, lower case. Fluent speakers shorten them in running
    /// speech ("to" as "tuh", "and" as "n"), and an engine hears a shortened word as a weak
    /// one. They are no evidence of anything, as words or for their sounds.
    pub fn grammar_words(self) -> &'static [&'static str] {
        match self {
            Language::English => ENGLISH,
            Language::Spanish => SPANISH,
            Language::French => FRENCH,
            Language::German => GERMAN,
            Language::Italian => ITALIAN,
            Language::Portuguese => PORTUGUESE,
            Language::Russian => RUSSIAN,
        }
    }

    /// Whether the language writes a shortened grammar word onto the word after it with an
    /// apostrophe ("l'heure", "dell'anno"), so that what follows the apostrophe is the word.
    /// Elsewhere an apostrophe marks a contraction ("don't"), which is a grammar word whole.
    fn elides(self) -> bool {
        matches!(self, Language::French | Language::Italian)
    }

    /// Whether `word` (lower case) is a word of content: not a number, a grammar word or a
    /// contraction of one. Fluent speakers shorten those, so a low score on one says little.
    pub fn is_content(self, word: &str) -> bool {
        let word = match word.rsplit_once('\'') {
            Some((_, after)) if self.elides() => after,
            _ => word,
        };
        !word.is_empty() && word.chars().all(char::is_alphabetic) && !self.grammar_words().contains(&word) && !self.is_shorthand(word)
    }

    /// Whether `word` (lower case) stands for something that is said otherwise than it is
    /// written: a letter by itself, or a short form of another word ("Dr."). Its full stop is
    /// not kept with a word, and without one an engine takes it for something else ("dr" is
    /// the "drive" of an address), so nobody can be told how they say it.
    pub fn is_shorthand(self, word: &str) -> bool {
        word.chars().count() == 1 || self.short_forms().contains(&word)
    }

    /// The short forms a transcriber writes in running speech, lower case and without
    /// their full stops.
    fn short_forms(self) -> &'static [&'static str] {
        match self {
            Language::English => &["dr", "mr", "mrs", "ms", "st", "jr", "sr", "prof", "mc", "vs", "etc"],
            Language::Spanish => &["dr", "dra", "sr", "sra", "srta", "ud", "uds", "etc"],
            Language::French => &["dr", "mme", "mlle", "st", "ste", "etc"],
            Language::German => &["dr", "hr", "fr", "prof", "bzw", "usw", "etc"],
            Language::Italian => &["dott", "sig", "prof", "ecc"],
            Language::Portuguese => &["dr", "dra", "sr", "sra", "prof", "etc"],
            Language::Russian => &["др", "тд", "тп"],
        }
    }
}

/// Whose numbers these are: one engine's, of speech in one language. The two are in the
/// keys of everything scored, so a day can be scored by two engines side by side, a person
/// can go from one language to another and back, and each keeps a history of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct Scoring {
    pub language: Language,
    #[serde(rename = "engine")]
    pub scorer: ScorerKind,
}

impl Scoring {
    pub const fn new(language: Language, scorer: ScorerKind) -> Self {
        Self { language, scorer }
    }

    /// The scoring a pair of stored names stands for, if this build knows both and the
    /// engine scores the language.
    pub fn from_ids(language: &str, engine: &str) -> Option<Self> {
        let scoring = Self::new(Language::from_id(language)?, ScorerKind::from_id(engine)?);
        scoring.scorer.scores(scoring.language).then_some(scoring)
    }

    /// The name the engine's numbers are stored under.
    pub fn engine(self) -> &'static str {
        self.scorer.id()
    }

    /// The same language by another engine.
    pub fn by(self, scorer: ScorerKind) -> Self {
        Self { scorer, ..self }
    }

    /// Every scoring of the language, this one first: the order in which to look for
    /// numbers to show. What another engine scored is still the person's, and is shown
    /// under that engine's name where this one has nothing yet.
    pub fn first(self) -> impl Iterator<Item = Scoring> {
        self.scorer.first().filter(move |scorer| scorer.scores(self.language)).map(move |scorer| self.by(scorer))
    }

    /// What the engine's rating ([`crate::engine::Scored::rating`]) gives a clear reading
    /// by a fluent voice. No engine gives such a reading 1.0: they learned the scale from
    /// people rating learners, who rarely gave the top mark. Measured with a voice of the
    /// Mac saying single words, and taken a little under the middle one: by the first
    /// engine (version 1.6.0) on 2026-12-25, 0.94 over 58 English words and 0.87 to 0.90
    /// over 43 words of each other language; by the second on 2026-12-09, 0.79 over 59
    /// English words. An engine's next version is measured again before it is pinned.
    pub fn fluent_rating(self) -> f64 {
        match (self.scorer, self.language) {
            (ScorerKind::OpenPronounce, _) => 0.8,
            (ScorerKind::Pronunciada, Language::English) => 0.9,
            (ScorerKind::Pronunciada, _) => 0.85,
        }
    }

    /// Where a rating stands between poor and fluent, 0 to 1, for its colour: a quarter and
    /// below is poor, three quarters and above good (`chart::graded` in the app). One rule
    /// for every rating wherever it is shown, of speech and of practice: the same 86 was good
    /// on one page and middling on the next, and a colour that has two meanings has none.
    /// Good begins where a practice try is clean, and poor fifteen points under that: a
    /// Russian voice reading English sentences is rated 76 where voices of English are rated
    /// 91 (2026-12-25). It is of the rating as it is written, so that no two 85s differ.
    pub fn grade(self, rating: f64) -> f64 {
        let written = (rating * 100.0).round() / 100.0;
        // Three quarters of the way at a clean rating, one quarter fifteen points under it.
        (0.75 + (written - self.clean_rating()) / 0.3 + 1e-9).clamp(0.0, 1.0)
    }

    /// A practice try is clean from this rating up: a little under where the lowest tenth
    /// of the same voice's words began (English 0.89 by the first engine and 0.69 by the
    /// second; the other languages 0.82 to 0.84).
    pub fn clean_rating(self) -> f64 {
        match (self.scorer, self.language) {
            (ScorerKind::OpenPronounce, _) => 0.7,
            (ScorerKind::Pronunciada, Language::English) => 0.85,
            (ScorerKind::Pronunciada, _) => 0.8,
        }
    }

    /// Every scoring of `language`, in the engines' own order.
    pub fn all(language: Language) -> impl Iterator<Item = Scoring> {
        ScorerKind::ALL.into_iter().filter(move |scorer| scorer.scores(language)).map(move |scorer| Scoring::new(language, scorer))
    }
}

const ENGLISH: &[&str] = &[
    "a", "an", "the", "and", "or", "but", "nor", "so", "if", "than", "then", "that", "this", "these", "those", "to",
    "of", "in", "on", "at", "for", "from", "with", "by", "as", "into", "about", "is", "are", "was", "were", "be",
    "been", "am", "do", "does", "did", "have", "has", "had", "can", "could", "will", "would", "shall", "should",
    "must", "may", "might", "i", "you", "he", "she", "it", "we", "they", "me", "him", "her", "us", "them", "my",
    "your", "his", "its", "our", "their", "not", "no", "yes", "there", "here", "just", "what", "which", "who",
    "when", "where", "how", "why", "some", "any", "all", "up", "out", "okay", "ok", "oh", "um", "uh",
];

const SPANISH: &[&str] = &[
    "el", "la", "los", "las", "un", "una", "unos", "unas", "lo", "al", "del", "y", "e", "o", "u", "pero", "ni",
    "que", "si", "como", "de", "en", "a", "por", "para", "con", "sin", "sobre", "entre", "hasta", "desde", "es",
    "son", "era", "eran", "fue", "ser", "estar", "está", "están", "estoy", "he", "ha", "han", "hay", "había", "yo",
    "tú", "él", "ella", "nosotros", "ellos", "ellas", "usted", "me", "te", "se", "nos", "le", "les", "mi", "tu",
    "su", "mis", "sus", "no", "sí", "muy", "más", "ya", "también", "este", "esta", "esto", "estos", "estas", "ese",
    "esa", "eso", "qué", "quién", "cuando", "cuándo", "donde", "dónde", "cómo", "porque", "pues", "bueno", "eh",
];

const FRENCH: &[&str] = &[
    "le", "la", "les", "un", "une", "des", "du", "de", "au", "aux", "et", "ou", "mais", "ni", "donc", "car", "que",
    "qui", "quoi", "si", "comme", "à", "en", "dans", "sur", "sous", "par", "pour", "avec", "sans", "chez", "vers",
    "est", "sont", "était", "être", "suis", "es", "sommes", "êtes", "ai", "as", "a", "avons", "avez", "ont",
    "avait", "je", "tu", "il", "elle", "on", "nous", "vous", "ils", "elles", "me", "te", "se", "lui", "leur", "moi",
    "toi", "mon", "ma", "mes", "ton", "ta", "tes", "son", "sa", "ses", "notre", "votre", "nos", "vos", "ne", "pas",
    "non", "oui", "y", "ce", "cet", "cette", "ces", "ça", "cela", "très", "plus", "où", "quand", "comment",
    "pourquoi", "alors", "bon", "ben", "euh",
];

const GERMAN: &[&str] = &[
    "der", "die", "das", "den", "dem", "des", "ein", "eine", "einen", "einem", "einer", "eines", "und", "oder",
    "aber", "denn", "doch", "dass", "ob", "wenn", "als", "wie", "weil", "zu", "von", "in", "im", "an", "am", "auf",
    "aus", "bei", "mit", "nach", "für", "über", "unter", "um", "durch", "vor", "zum", "zur", "ist", "sind", "war",
    "waren", "sein", "bin", "bist", "seid", "habe", "hast", "hat", "haben", "hatte", "hatten", "werden", "wird",
    "wurde", "kann", "können", "muss", "soll", "will", "ich", "du", "er", "sie", "es", "wir", "ihr", "man", "mich",
    "dich", "sich", "mir", "dir", "ihm", "ihn", "uns", "euch", "ihnen", "mein", "dein", "ihre", "unser", "nicht",
    "kein", "ja", "nein", "so", "da", "hier", "dann", "auch", "noch", "nur", "schon", "sehr", "was", "wer", "wo",
    "wann", "warum", "also", "äh", "ähm",
];

const ITALIAN: &[&str] = &[
    "il", "lo", "la", "i", "gli", "le", "un", "uno", "una", "e", "ed", "o", "ma", "né", "che", "chi", "se", "come",
    "di", "a", "da", "in", "con", "su", "per", "tra", "fra", "del", "dello", "della", "dei", "degli", "delle", "al",
    "allo", "alla", "ai", "agli", "alle", "dal", "dalla", "nel", "nella", "nei", "sul", "sulla", "è", "sono", "era",
    "erano", "essere", "sei", "siamo", "siete", "ho", "hai", "ha", "abbiamo", "avete", "hanno", "aveva", "io", "tu",
    "lui", "lei", "noi", "voi", "loro", "mi", "ti", "si", "ci", "vi", "li", "ne", "mio", "mia", "tuo", "tua", "suo",
    "sua", "non", "no", "sì", "più", "molto", "questo", "questa", "quello", "quella", "cosa", "dove", "quando",
    "perché", "anche", "già", "allora", "ecco", "beh", "eh",
];

const PORTUGUESE: &[&str] = &[
    "o", "a", "os", "as", "um", "uma", "uns", "umas", "e", "ou", "mas", "nem", "que", "se", "como", "de", "em",
    "por", "para", "com", "sem", "sobre", "entre", "até", "desde", "do", "da", "dos", "das", "no", "na", "nos",
    "nas", "ao", "à", "aos", "às", "pelo", "pela", "é", "são", "era", "eram", "foi", "ser", "estar", "está",
    "estão", "estou", "tem", "têm", "tinha", "há", "eu", "tu", "você", "ele", "ela", "nós", "eles", "elas", "me",
    "te", "lhe", "lhes", "meu", "minha", "seu", "sua", "teu", "tua", "não", "sim", "muito", "mais", "já", "também",
    "este", "esta", "isto", "esse", "essa", "isso", "aquele", "aquela", "quem", "quando", "onde", "porque", "então",
    "né", "bom", "ah", "eh",
];

const RUSSIAN: &[&str] = &[
    "и", "а", "но", "или", "да", "нет", "не", "ни", "что", "как", "если", "то", "же", "бы", "ли", "в", "во", "на",
    "с", "со", "к", "ко", "у", "о", "об", "от", "до", "из", "за", "по", "для", "при", "над", "под", "без", "через",
    "это", "этот", "эта", "эти", "тот", "та", "те", "я", "ты", "он", "она", "оно", "мы", "вы", "они", "меня",
    "тебя", "его", "её", "ее", "нас", "вас", "их", "мне", "тебе", "ему", "ей", "нам", "вам", "им", "мой", "моя",
    "твой", "свой", "наш", "ваш", "был", "была", "было", "были", "есть", "быть", "так", "там", "тут", "здесь",
    "вот", "уже", "ещё", "еще", "тоже", "только", "очень", "где", "когда", "кто", "чем", "чтобы", "потому", "ну",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_language_is_stored_by_its_code_and_an_unknown_code_is_no_language() {
        for language in Language::ALL {
            assert_eq!(Language::from_id(language.id()), Some(language));
            assert_eq!(serde_json::to_string(&language).unwrap(), format!("\"{}\"", language.id()));
            assert!(language.locale().starts_with(language.id()), "{}", language.locale());
        }
        assert_eq!(Language::from_id("xx"), None);
        assert_eq!(Language::default(), Language::English);
    }

    #[test]
    fn a_grammar_word_is_no_evidence_in_its_own_language_only() {
        assert!(!Language::English.is_content("the") && Language::English.is_content("think"));
        assert!(!Language::German.is_content("die"), "an article in German");
        assert!(Language::English.is_content("die"), "and a verb in English");
        assert!(!Language::Russian.is_content("что") && Language::Russian.is_content("разработка"));
        for language in Language::ALL {
            assert!(!language.is_content("") && !language.is_content("2026"));
            for word in language.grammar_words() {
                assert_eq!(*word, word.to_lowercase(), "words are compared in lower case");
                assert!(word.chars().all(char::is_alphabetic), "{word}");
            }
        }
    }

    #[test]
    fn what_is_said_otherwise_than_it_is_written_is_no_word() {
        for short in ["dr", "ms", "vs", "d", "x"] {
            assert!(Language::English.is_shorthand(short) && !Language::English.is_content(short), "{short}");
        }
        for word in ["doctor", "pdf", "pr", "go", "ox"] {
            assert!(!Language::English.is_shorthand(word) && Language::English.is_content(word), "{word}");
        }
        assert!(Language::German.is_shorthand("usw") && !Language::English.is_shorthand("usw"));
        for language in Language::ALL {
            for short in language.short_forms() {
                assert_eq!(*short, crate::nightly::word_key(short), "as a word is kept");
                assert!(!language.grammar_words().contains(short), "{short}");
            }
        }
    }

    #[test]
    fn a_word_written_onto_an_article_counts_and_a_contraction_does_not() {
        assert!(Language::French.is_content("l'entreprise") && Language::Italian.is_content("dell'anno"));
        assert!(!Language::French.is_content("j'ai") && !Language::French.is_content("qu'il"));
        assert!(Language::French.is_content("aujourd'hui"));
        assert!(!Language::English.is_content("don't") && !Language::German.is_content("geht's"));
    }

    #[test]
    fn the_second_engine_scores_english_alone() {
        let english: Vec<ScorerKind> = Scoring::all(Language::English).map(|scoring| scoring.scorer).collect();
        assert_eq!(english, ScorerKind::ALL);
        let german: Vec<Scoring> = Scoring::all(Language::German).collect();
        assert_eq!(german, [Scoring::new(Language::German, ScorerKind::Pronunciada)]);

        assert_eq!(Scoring::from_ids("de", "pronunciada"), Some(german[0]));
        assert_eq!(Scoring::from_ids("de", "openpronounce"), None);
        assert_eq!(Scoring::from_ids("xx", "pronunciada"), None);
        assert_eq!(Scoring::from_ids("en", "another"), None);

        let chosen = Scoring::new(Language::English, ScorerKind::OpenPronounce);
        let order: Vec<ScorerKind> = chosen.first().map(|scoring| scoring.scorer).collect();
        assert_eq!(order, [ScorerKind::OpenPronounce, ScorerKind::Pronunciada]);
        assert_eq!(german[0].first().count(), 1);
    }

    #[test]
    fn a_fluent_reading_can_be_clean_in_every_language_by_every_engine() {
        for by in Language::ALL.into_iter().flat_map(Scoring::all) {
            assert!(by.clean_rating() < by.fluent_rating(), "{by:?}");
            assert!(by.grade(by.fluent_rating()) > 0.75, "{by:?}: a fluent voice's is good");
        }
        // A language's own scale: what is good in German is short of it in English.
        let (english, german) = (Scoring::default(), Scoring::new(Language::German, ScorerKind::Pronunciada));
        assert!(german.grade(0.82) > 0.75 && english.grade(0.82) < 0.75);
    }

    #[test]
    fn a_rating_has_one_colour_wherever_it_is_shown() {
        let of = |scorer, rating| {
            let grade = Scoring::new(Language::English, scorer).grade(rating);
            if grade < 0.25 { "red" } else if grade < 0.75 { "orange" } else { "green" }
        };
        use ScorerKind::{OpenPronounce, Pronunciada};
        // Good from where a practice try is clean, poor under fifteen points less.
        assert_eq!([0.85, 0.84, 0.70, 0.69].map(|rating| of(Pronunciada, rating)), ["green", "orange", "orange", "red"]);
        assert_eq!([0.70, 0.69, 0.55, 0.54].map(|rating| of(OpenPronounce, rating)), ["green", "orange", "orange", "red"], "each engine by its own scale");
        // It is the number as it is written that has the colour: two 85s are alike.
        assert_eq!([0.8451, 0.8549, 0.8449].map(|rating| of(Pronunciada, rating)), ["green", "green", "orange"]);
        let scoring = Scoring::new(Language::English, Pronunciada);
        assert_eq!((scoring.grade(0.2), scoring.grade(1.0)), (0.0, 1.0));
    }
}
