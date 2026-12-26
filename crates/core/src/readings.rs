//! Texts to read aloud on the Practice page ([`crate::reading`]).
//!
//! The readings that come with the app were written for it, so that every one of them is
//! the app's own and no other text's licence comes with it. They are of three kinds, from
//! what is easiest to say to what is hardest: single sentences that each lean on a sound
//! learners of the language find hard, a paragraph of everyday talk at work, and a dense
//! paragraph of long words and numbers. English has several of each; every other language
//! has one of each, written to the same plan and not yet read by someone fluent in it.
//!
//! A person can read a text of their own instead. [`prompt`] writes what they can hand to
//! any assistant to get one made of the words their week came out weak on: the app sends
//! nothing anywhere, and the person carries the prompt out and the text back.

use serde::Serialize;

use crate::Language;

/// How hard a reading is to say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Kind {
    /// Single sentences, one breath each.
    Short,
    /// A paragraph as people talk at work.
    Everyday,
    /// Long words, clusters of consonants, numbers.
    Dense,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Short, Kind::Everyday, Kind::Dense];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Short => "Short Sentences",
            Kind::Everyday => "Everyday",
            Kind::Dense => "Dense",
        }
    }
}

/// A reading that comes with the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Reading {
    pub kind: Kind,
    /// What it is called in a list, in the app's own language.
    pub title: &'static str,
    pub text: &'static str,
}

const fn short(title: &'static str, text: &'static str) -> Reading {
    Reading { kind: Kind::Short, title, text }
}

const fn everyday(title: &'static str, text: &'static str) -> Reading {
    Reading { kind: Kind::Everyday, title, text }
}

const fn dense(title: &'static str, text: &'static str) -> Reading {
    Reading { kind: Kind::Dense, title, text }
}

/// The readings of `language`, the easiest kind first.
pub fn of(language: Language) -> &'static [Reading] {
    match language {
        Language::English => ENGLISH,
        Language::Spanish => SPANISH,
        Language::French => FRENCH,
        Language::German => GERMAN,
        Language::Italian => ITALIAN,
        Language::Portuguese => PORTUGUESE,
        Language::Russian => RUSSIAN,
    }
}

const ENGLISH: &[Reading] = &[
    short(
        "The two th sounds",
        "Thank you for the three things you sent on Thursday. I think this method is better than the other one. \
         They gathered their thoughts and then went through them together. Both of my brothers live north of the river. \
         There is nothing wrong with the third version, though. The weather this month is worth talking about. \
         Is that the thing you thought it was? Neither of them wanted to breathe through the cloth.",
    ),
    short(
        "w and v",
        "We will wait for the weather to get warmer this week. Very few visitors leave the village before seven. \
         Which version of the software were we working with? I have never travelled west of Vienna in winter. \
         The view over the valley was worth every wet mile. Would you move the vase away from the window? \
         Every evening we walk eleven miles, whatever the wind. One of the seven was wearing a very warm vest.",
    ),
    short(
        "r and l",
        "The red river runs along the road to the right. Please leave the yellow letters on the little table. \
         Laura rarely reads the rules, but she really tries. A light rain fell all through the early morning. \
         The library closes early on the last Friday of April. Carry the large glass very carefully around the corner. \
         Several travellers arrived late and left alone. Their lawyer will reply to our letter fairly early.",
    ),
    short(
        "Long and short vowels",
        "The ship left the beach before the sheep were fed. She will sit in this seat until the meeting begins. \
         Look, the cook took the good book to the pool at noon. The man sent ten men to mend the fence. \
         Walk to work early, and talk at work less. My cousin came by bus with a bag and a cap. \
         Hot coffee costs a lot, so I bought a small cold one. It is a pity that the city is so busy this week.",
    ),
    everyday(
        "The plan for the week",
        "This morning the team met to talk through the plan for the week. Three things were on the list: the version we \
         ship on Thursday, the review that is still waiting, and a problem with the search that nobody could explain. \
         I think the first two are easy. The third one worries me, because it only shows up when several people use the \
         same view at once. We agreed to measure it before we change anything. If the numbers look the way I expect, we \
         will have an answer by Wednesday.",
    ),
    everyday(
        "Asking for help",
        "Could I ask you for a favour? I have been looking at this error since yesterday, and I am not getting anywhere. \
         The service works well with small files, but with larger ones it stops halfway through and says nothing. \
         I thought it was the network at first. Then I watched the memory, and that was not it either. Would you have \
         half an hour this afternoon to look at it with me? I will bring everything I have tried so far.",
    ),
    everyday(
        "Moving a meeting",
        "I am sorry, but we have to move the meeting. Two of us will be travelling on Tuesday, and the room is not free \
         on Wednesday morning. Thursday at three would work for everybody, I think. Nothing else changes: we will still \
         go through the results first and then talk about what to do next. If Thursday is difficult for you, let me \
         know today, and I will look for another time this week.",
    ),
    everyday(
        "Explaining a decision",
        "We decided to rewrite the oldest part of the system rather than repair it again. It was not an easy decision. \
         The old code works, and everyone is used to it. But every change there takes three times longer than it should, \
         and only two people really understand how it fits together. The new version will do less, and it will be much \
         easier to read. We will move one piece at a time, so that nothing breaks while we work.",
    ),
    everyday(
        "A day at the lake",
        "On Saturday we drove out to the lake, about an hour north of the city. The weather was better than they had \
         promised: warm, with a little wind. We walked around the whole shore, which took most of the morning, and then \
         had lunch in a village on the other side. The children wanted to swim, although the water was very cold. \
         I watched from the beach with a cup of coffee. It was the first quiet day in several weeks.",
    ),
    dense(
        "An incident",
        "Although the architecture was thoroughly reviewed, the sixth release revealed an unexpected vulnerability in the \
         authentication service. Particularly worrying was the variability of its response times: three hundred and \
         thirty milliseconds on average, yet occasionally several thousand. The engineers hypothesized that asynchronous \
         requests were overwhelming the scheduler. They deliberately reproduced the circumstances in an isolated \
         environment before recommending anything irreversible. Eventually the explanation proved embarrassingly \
         straightforward: a configuration parameter had been inadvertently duplicated.",
    ),
    dense(
        "An estimate",
        "Estimating the effort accurately is notoriously difficult, particularly when the requirements are still \
         evolving. Our preliminary calculation suggested approximately fourteen weeks, with a probability of roughly \
         seventy percent. Subsequently, the infrastructure specialists identified three additional dependencies, each \
         requiring its own compatibility verification. Realistically, therefore, we should communicate an interval \
         rather than a single figure: between sixteen and twenty-two weeks, depending on how quickly the authorization \
         issues are resolved. Anything narrower would be statistically indefensible.",
    ),
    dense(
        "A comparison",
        "The two algorithms differ substantially in their characteristics. The first is theoretically elegant and \
         comparatively economical with memory, but its performance deteriorates exponentially as the vocabulary grows. \
         The second is considerably less sophisticated; nevertheless, it scales almost linearly and tolerates incomplete \
         or inconsistent input remarkably well. Having evaluated both against thirteen representative workloads, we \
         unanimously preferred the second. Its occasional inaccuracies are negligible, whereas the unpredictability of \
         the first would be unacceptable in production.",
    ),
];

const SPANISH: &[Reading] = &[
    short(
        "r, j, ll and ñ",
        "El perro de Rosa corre rápido por la carretera. Jorge trabaja en junio y julio, pero no en agosto. \
         La niña pequeña llegó ayer con una botella llena de agua. Tardaron tres días en traer el otro tren. \
         Hace mucho ruido cuando llueve en la ciudad. Quiero que vengan a verme el viernes por la tarde. \
         Ese ejercicio exige mucha paciencia y un poco de suerte. El guía de la agencia siguió hablando sin descansar.",
    ),
    everyday(
        "The plan for the week",
        "Esta mañana nos reunimos para hablar del plan de la semana. Había tres cosas en la lista: la versión que \
         entregamos el jueves, la revisión que todavía está pendiente y un problema con la búsqueda que nadie ha sabido \
         explicar. Creo que las dos primeras son fáciles. La tercera me preocupa, porque solo aparece cuando varias \
         personas usan la misma pantalla a la vez. Hemos decidido medirlo antes de cambiar nada.",
    ),
    dense(
        "An incident",
        "Aunque la arquitectura se había revisado minuciosamente, la sexta versión reveló una vulnerabilidad inesperada \
         en el servicio de autenticación. Resultaba especialmente preocupante la variabilidad de los tiempos de \
         respuesta: trescientos treinta milisegundos de media y, ocasionalmente, varios miles. Los ingenieros \
         reprodujeron deliberadamente las circunstancias en un entorno aislado antes de recomendar nada irreversible. \
         Finalmente, la explicación resultó sorprendentemente sencilla: un parámetro de configuración se había duplicado \
         por descuido.",
    ),
];

const FRENCH: &[Reading] = &[
    short(
        "Nasal vowels, u and r",
        "Un bon vin blanc se boit lentement, entre amis. Tu as vu la rue où nous avons vécu ? \
         Le train de Paris arrive rarement à l'heure prévue. Elle a peur que sa sœur ne vienne pas ce soir. \
         Nous prenons le chemin le plus long en juin. Il pleut depuis huit jours, et la nuit est froide. \
         Les enfants attendent leurs parents devant le grand jardin. Quel plaisir de vous revoir après toutes ces années !",
    ),
    everyday(
        "The plan for the week",
        "Ce matin, l'équipe s'est réunie pour parler du programme de la semaine. Il y avait trois points sur la liste : \
         la version que nous livrons jeudi, la relecture qui attend toujours, et un problème de recherche que personne \
         n'a su expliquer. Je pense que les deux premiers sont faciles. Le troisième m'inquiète, parce qu'il n'apparaît \
         que lorsque plusieurs personnes utilisent le même écran en même temps. Nous avons décidé de le mesurer avant de \
         changer quoi que ce soit.",
    ),
    dense(
        "An incident",
        "Bien que l'architecture ait été minutieusement vérifiée, la sixième version a révélé une vulnérabilité \
         inattendue dans le service d'authentification. La variabilité des temps de réponse était particulièrement \
         préoccupante : trois cent trente millisecondes en moyenne, mais occasionnellement plusieurs milliers. \
         Les ingénieurs ont délibérément reproduit les circonstances dans un environnement isolé avant de recommander \
         quoi que ce soit d'irréversible. Finalement, l'explication s'est révélée étonnamment simple : un paramètre de \
         configuration avait été dupliqué par inadvertance.",
    ),
];

const GERMAN: &[Reading] = &[
    short(
        "ü, ö, ch and r",
        "Ich möchte früh am Morgen über die Brücke gehen. Das Mädchen lächelt freundlich und spricht ruhig. \
         Zwischen zwei Zügen bleibt uns eine Viertelstunde. Wir fahren nächste Woche mit dem Rad durch die Berge. \
         Die Küche ist kühl, aber das Zimmer ist gemütlich. Achtundachtzig Bücher stehen rechts im Schrank. \
         Können Sie mir bitte sagen, wo der Bahnhof ist? Ich weiß nicht, ob er heute oder erst übermorgen kommt.",
    ),
    everyday(
        "The plan for the week",
        "Heute Morgen hat sich das Team getroffen, um über den Plan für die Woche zu sprechen. Drei Dinge standen auf \
         der Liste: die Version, die wir am Donnerstag ausliefern, die Prüfung, die noch wartet, und ein Problem mit der \
         Suche, das niemand erklären konnte. Ich glaube, die ersten beiden sind einfach. Das dritte macht mir Sorgen, \
         weil es nur auftritt, wenn mehrere Leute gleichzeitig dieselbe Ansicht benutzen. Wir haben beschlossen, es zu \
         messen, bevor wir etwas ändern.",
    ),
    dense(
        "An incident",
        "Obwohl die Architektur gründlich geprüft worden war, zeigte die sechste Version eine unerwartete Schwachstelle \
         im Authentifizierungsdienst. Besonders beunruhigend war die Schwankung der Antwortzeiten: durchschnittlich \
         dreihundertdreißig Millisekunden, gelegentlich jedoch mehrere Tausend. Die Ingenieure stellten die Umstände \
         absichtlich in einer abgeschotteten Umgebung nach, bevor sie etwas Unumkehrbares empfahlen. Schließlich erwies \
         sich die Erklärung als überraschend einfach: Ein Konfigurationsparameter war versehentlich verdoppelt worden.",
    ),
];

const ITALIAN: &[Reading] = &[
    short(
        "Double consonants, gl, gn and r",
        "La nonna mette sette tazze sulla tavola. Ogni giugno la famiglia sogna la montagna. \
         Il treno per Roma parte raramente in orario. Che cosa hai chiesto al cuoco ieri sera? \
         Questa città è piccola, ma piace a tutti. Scendiamo a piedi fino alla spiaggia e poi usciamo in barca. \
         Mi piacerebbe sapere perché la porta è ancora aperta. Ho bevuto un caffè freddo con un cucchiaio di zucchero.",
    ),
    everyday(
        "The plan for the week",
        "Stamattina la squadra si è riunita per parlare del piano della settimana. C'erano tre cose nell'elenco: la \
         versione che consegniamo giovedì, la revisione che sta ancora aspettando e un problema con la ricerca che \
         nessuno ha saputo spiegare. Penso che le prime due siano facili. La terza mi preoccupa, perché compare soltanto \
         quando più persone usano la stessa schermata nello stesso momento. Abbiamo deciso di misurarlo prima di \
         cambiare qualsiasi cosa.",
    ),
    dense(
        "An incident",
        "Sebbene l'architettura fosse stata verificata accuratamente, la sesta versione ha rivelato una vulnerabilità \
         inaspettata nel servizio di autenticazione. Particolarmente preoccupante era la variabilità dei tempi di \
         risposta: trecentotrenta millisecondi in media, ma occasionalmente diverse migliaia. Gli ingegneri hanno \
         riprodotto deliberatamente le circostanze in un ambiente isolato prima di raccomandare qualcosa di \
         irreversibile. Alla fine la spiegazione si è rivelata sorprendentemente semplice: un parametro di \
         configurazione era stato duplicato inavvertitamente.",
    ),
];

const PORTUGUESE: &[Reading] = &[
    short(
        "Nasal vowels, lh, nh and r",
        "Minha irmã não vem amanhã de manhã. O filho da vizinha trabalha na montanha. \
         O carro do Ricardo corre rápido na estrada. Eles têm muitas razões para ficar em São Paulo. \
         A gente gosta de tomar café bem cedo. Você pode me dizer onde fica a estação? \
         Os meninos chegaram tarde e saíram sozinhos. Quero experimentar o pão quente com queijo.",
    ),
    everyday(
        "The plan for the week",
        "Hoje de manhã a equipe se reuniu para conversar sobre o plano da semana. Havia três coisas na lista: a versão \
         que entregamos na quinta-feira, a revisão que ainda está esperando e um problema com a busca que ninguém soube \
         explicar. Acho que as duas primeiras são fáceis. A terceira me preocupa, porque só aparece quando várias \
         pessoas usam a mesma tela ao mesmo tempo. Decidimos medir antes de mudar qualquer coisa.",
    ),
    dense(
        "An incident",
        "Embora a arquitetura tivesse sido revisada minuciosamente, a sexta versão revelou uma vulnerabilidade \
         inesperada no serviço de autenticação. Particularmente preocupante era a variabilidade dos tempos de resposta: \
         trezentos e trinta milissegundos em média, mas ocasionalmente vários milhares. Os engenheiros reproduziram \
         deliberadamente as circunstâncias em um ambiente isolado antes de recomendar qualquer coisa irreversível. \
         No fim, a explicação se mostrou surpreendentemente simples: um parâmetro de configuração tinha sido duplicado \
         por descuido.",
    ),
];

const RUSSIAN: &[Reading] = &[
    short(
        "ы, ш and щ, soft and hard",
        "Мы были рады, что вы пришли вовремя. Шесть женщин ещё ищут свои вещи. \
         Брат говорит, что хочет брать уроки. Утром в городе тихо, а вечером шумно. \
         Пожалуйста, скажите, где здесь ближайшая станция? Через час начнётся встреча, и я должен успеть. \
         Сегодня холодно, но завтра обещают тепло и солнце. Я думаю, что третий вариант лучше первых двух.",
    ),
    everyday(
        "The plan for the week",
        "Сегодня утром команда собралась, чтобы обсудить план на неделю. В списке было три пункта: версия, которую мы \
         выпускаем в четверг, проверка, которая всё ещё ждёт, и проблема с поиском, которую никто не смог объяснить. \
         Думаю, первые два пункта простые. Третий меня беспокоит, потому что он проявляется только тогда, когда \
         несколько человек одновременно работают с одним экраном. Мы решили сначала всё измерить, а потом уже что-то \
         менять.",
    ),
    dense(
        "An incident",
        "Хотя архитектуру тщательно проверили, шестая версия выявила неожиданную уязвимость в службе аутентификации. \
         Особенно тревожным было непостоянство времени ответа: в среднем триста тридцать миллисекунд, но иногда \
         несколько тысяч. Инженеры намеренно воспроизвели обстоятельства в изолированной среде, прежде чем рекомендовать \
         что-либо необратимое. В конце концов объяснение оказалось удивительно простым: один параметр конфигурации был \
         случайно продублирован.",
    ),
];

/// The most words a prompt names: an assistant asked to fit in more writes a list.
const MOST_WORDS: usize = 8;

/// What to hand an assistant to get a text to read, made of the person's own `words` (the
/// ones their week came out weak on, the weakest first) and with the `sounds` they are
/// working on, each as it is named to them ("th as in think"). It is in English whatever
/// the language practised, which any assistant reads, and asks for the text in that
/// language. Nothing of what the person said is in it but those words.
pub fn prompt(language: Language, words: &[String], sounds: &[String]) -> String {
    let name = language.name();
    let mut lines = vec![
        format!("I am practising my {name} pronunciation by reading aloud. Write a text in {name} for me to read."),
        String::new(),
        "- About 150 words in three short paragraphs, as plain text: no title, no list, no formatting.".to_owned(),
        format!("- Everyday spoken {name}, the way a person talks at work, in sentences of 8 to 16 words."),
    ];
    let words: Vec<&str> = words.iter().take(MOST_WORDS).map(String::as_str).collect();
    if !words.is_empty() {
        lines.push(format!("- Use each of these words at least twice, spread through the text: {}.", words.join(", ")));
    }
    if !sounds.is_empty() {
        lines.push(format!("- I am working on these sounds, so use other common words that have them too: {}.", sounds.join(", ")));
    }
    lines.push("- Write numbers out as words. No abbreviations.".to_owned());
    lines.push(String::new());
    lines.push("Reply with the text only.".to_owned());
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reading::sentences;

    #[test]
    fn every_language_has_a_reading_of_each_kind_the_easiest_first() {
        for language in Language::ALL {
            let readings = of(language);
            for kind in Kind::ALL {
                assert!(readings.iter().any(|reading| reading.kind == kind), "{language:?} has no {kind:?} reading");
            }
            let order: Vec<usize> = readings.iter().map(|reading| Kind::ALL.iter().position(|kind| *kind == reading.kind).unwrap()).collect();
            assert!(order.is_sorted(), "{language:?}: {order:?}");
            let mut titles: Vec<(Kind, &str)> = readings.iter().map(|reading| (reading.kind, reading.title)).collect();
            titles.dedup();
            assert_eq!(titles.len(), readings.len(), "{language:?}: a list names each reading apart");
        }
        assert!(of(Language::English).len() >= 9, "the language most people practise has several of each");
    }

    #[test]
    fn a_reading_is_cut_into_sentences_a_reader_can_say_in_one_go() {
        for language in Language::ALL {
            for reading in of(language) {
                let cut = sentences(reading.text);
                assert!(cut.len() >= 4, "{language:?} {}: {cut:?}", reading.title);
                for sentence in &cut {
                    let words = sentence.split_whitespace().count();
                    assert!((2..=30).contains(&words), "{language:?} {}: {words} words in {sentence:?}", reading.title);
                    assert!(!sentence.contains("  ") && !sentence.contains('\n'), "{sentence:?}");
                }
                // A short reading is a sentence to a line: none of them is cut in two.
                if reading.kind == Kind::Short {
                    assert_eq!(cut.len(), 8, "{language:?} {}: {cut:?}", reading.title);
                }
            }
        }
    }

    #[test]
    fn a_prompt_names_the_language_the_words_and_the_sounds_and_nothing_else_of_the_person() {
        let words: Vec<String> = ["think", "version", "three"].iter().map(|word| (*word).to_owned()).collect();
        let sounds = vec!["th as in think".to_owned(), "v as in very".to_owned()];
        let prompt_text = prompt(Language::English, &words, &sounds);
        assert!(prompt_text.starts_with("I am practising my English pronunciation by reading aloud. Write a text in English for me to read."));
        assert!(prompt_text.contains("- Use each of these words at least twice, spread through the text: think, version, three."));
        assert!(prompt_text.contains("use other common words that have them too: th as in think, v as in very."));
        assert!(prompt_text.ends_with("Reply with the text only."));

        // Another language is asked for by its name; with nothing weak, nothing is named.
        let plain = prompt(Language::German, &[], &[]);
        assert!(plain.contains("Write a text in German") && plain.contains("Everyday spoken German"));
        assert!(!plain.contains("these words") && !plain.contains("these sounds"));
        // More words than a text of that length can hold are not asked for.
        let many: Vec<String> = (0..20).map(|n| format!("word{n}")).collect();
        let long = prompt(Language::English, &many, &[]);
        assert!(long.contains("word7.") && !long.contains("word8"));
    }
}
