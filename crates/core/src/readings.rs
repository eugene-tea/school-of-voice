//! Texts to read aloud on the Practice page ([`crate::reading`]).
//!
//! The readings that come with the app were written for it, so that every one of them is
//! the app's own and no other text's licence comes with it. They are of three kinds, from
//! what is easiest to say to what is hardest: single sentences that each lean on a sound
//! learners of the language find hard, a paragraph of everyday talk at work, and a dense
//! paragraph of long words and numbers. A fourth kind is not the app's own writing and is
//! nobody's either: the classics of speech practice, which are the tongue twisters and
//! pangrams a language has handed down, long out of copyright, and one old fable retold
//! here. The passages that speech clinics and phoneticians use are somebody's text, and
//! are left out. English has many of each; every other language
//! has two of each, written to the same plan and not yet read by someone fluent in it.
//!
//! A person can read a text of their own instead. [`prompt`] writes what they can hand to
//! any assistant to get one made of the words their week came out weak on: the app sends
//! nothing anywhere, and the person carries the prompt out and the text back.

use serde::Serialize;

use crate::history::{self, WordOrder};
use crate::{Db, Language, Result, Settings, report, session};

/// How a person practises: one of three ways.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Way {
    /// Whatever is said is written down: a book of one's own, or just talking.
    #[default]
    Free,
    /// One of the readings that come with the app.
    Readings,
    /// A text the person writes or pastes.
    Own,
}

impl Way {
    pub const ALL: [Way; 3] = [Way::Free, Way::Readings, Way::Own];
}

/// How hard a reading is to say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Kind {
    /// Single sentences, one breath each.
    Short,
    /// What a language has handed down for practice: tongue twisters, pangrams.
    Classic,
    /// A paragraph as people talk at work.
    Everyday,
    /// Long words, clusters of consonants, numbers.
    Dense,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Short, Kind::Classic, Kind::Everyday, Kind::Dense];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Short => "Short Sentences",
            Kind::Classic => "Classics",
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

const fn classic(title: &'static str, text: &'static str) -> Reading {
    Reading { kind: Kind::Classic, title, text }
}

const fn everyday(title: &'static str, text: &'static str) -> Reading {
    Reading { kind: Kind::Everyday, title, text }
}

const fn dense(title: &'static str, text: &'static str) -> Reading {
    Reading { kind: Kind::Dense, title, text }
}

/// The reading of English that leans on each sound, by its title. The other languages'
/// readings lean on several sounds each and are not looked up by one.
const LEANS_ON: &[(&str, &[&str])] = &[
    ("The two th sounds", &["θ", "ð"]),
    ("w and v", &["w", "v"]),
    ("r and l", &["ɹ", "r", "l", "ɫ"]),
    ("Long and short vowels", &["i", "iː", "ɪ", "u", "uː", "ʊ"]),
    ("s, z and sh", &["s", "z", "ʃ"]),
    ("ch, j and y", &["tʃ", "dʒ", "j"]),
    ("h, and letters that are silent", &["h"]),
    ("p, t and k", &["p", "t", "k"]),
    ("n, m and ng", &["n", "m", "ŋ"]),
    ("Word stress", &[crate::report::STRESS]),
];

/// The reading to practise a sound with, by its place among the language's. None where no
/// reading was written for it.
pub fn for_sound(language: Language, ipa: &str) -> Option<usize> {
    if language != Language::English {
        return None;
    }
    let (title, _) = LEANS_ON.iter().find(|(_, sounds)| sounds.contains(&ipa))?;
    of(language).iter().position(|reading| reading.title == *title)
}

/// What the reading made of a person's bookmarks is called ([`of_bookmarks`]).
pub const BOOKMARKED: &str = "Bookmarked Words";
/// A sentence of that reading has this many words: fewer is no sentence, and more is not
/// said in one breath.
const SENTENCE_WORDS: std::ops::RangeInclusive<usize> = 4..=15;
/// How many sentences it has at the most: a few minutes.
const MOST_BOOKMARKED: usize = 12;
/// And how many the reading of one word has ([`of_word`]): a minute.
const MOST_OF_WORD: usize = 6;

/// A reading of the person's own sentences, one for each bookmarked word they said it in,
/// the words that come out right least often first: what they really say, with the words
/// they chose to work on in it. Of the sentences of a word it is one the word was weak in,
/// and of those the newest. A sentence with several of the words is there once.
///
/// It is made of the recordings still kept, each time it is asked for, and is written
/// nowhere: a sentence is gone from it when its recording goes.
pub fn of_bookmarks(db: &Db, settings: &Settings, today: &str) -> Result<Vec<String>> {
    let by = settings.scoring();
    let standing = history::load_by(db, settings, today, by)?;
    let mut sentences: Vec<String> = Vec::new();
    for marked in history::marked(&standing, WordOrder::Lowest, &report::window_start(today), today) {
        if sentences.len() == MOST_BOOKMARKED {
            break;
        }
        let has = |sentence: &str| session::written(sentence).iter().any(|(_, word)| *word == marked.word);
        if sentences.iter().any(|sentence| has(sentence)) {
            continue;
        }
        sentences.extend(sentences_with(db, &marked.word, settings, 1)?);
    }
    Ok(sentences)
}

/// A reading of the person's own sentences with `word` in them, for a score a word by itself
/// cannot have ([`crate::scale::ACCENT_WORDS`]): the ones it was weak in first, then the
/// newest. Empty where what is kept has too few words of such sentences to be scored by.
pub fn of_word(db: &Db, word: &str, settings: &Settings) -> Result<Vec<String>> {
    let sentences = sentences_with(db, word, settings, MOST_OF_WORD)?;
    let words: usize = sentences.iter().map(|sentence| sentence.split_whitespace().count()).sum();
    Ok(if words < crate::scale::ACCENT_WORDS as usize { Vec::new() } else { sentences })
}

/// What the person said with `word` in it that can be read as a sentence, `most` of them and
/// each once: the ones the word was weak in first, and of those the newest. What was said for
/// practice is none of it.
fn sentences_with(db: &Db, word: &str, settings: &Settings, most: usize) -> Result<Vec<String>> {
    let mut sentences: Vec<String> = Vec::new();
    let Some(found) = report::find_word(db, word, settings)? else { return Ok(sentences) };
    let mut said: Vec<&report::Occurrence> = found.occurrences.iter().filter(|said| !said.bundle_id.as_deref().is_some_and(session::is_here)).collect();
    said.sort_by_key(|said| (!said.weak, std::cmp::Reverse((said.clip_started_at, said.position))));
    for said in said {
        if sentences.len() == most {
            break;
        }
        let Some(transcript) = db.transcript(said.clip_id)? else { continue };
        let Some(segment) = usize::try_from(said.segment).ok().and_then(|at| transcript.segments.get(at)) else { continue };
        let read = crate::reading::sentences(&segment.text).into_iter().find(|sentence| {
            SENTENCE_WORDS.contains(&sentence.split_whitespace().count()) && session::written(sentence).iter().any(|(_, written)| written == word)
        });
        sentences.extend(read.filter(|read| !sentences.contains(read)));
    }
    Ok(sentences)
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
    short(
        "s, z and sh",
        "She sells six fresh fish at the seaside shop. His eyes close as soon as the music rises. The zoo is closed on \
         Sundays in the winter season. Please wash these dishes and shut the kitchen shelves. Susan says the prices seem \
         to rise every season. Is this the shortest and easiest way to the station? She was sure the shoes were the wrong \
         size. These roses smell fresh, and so does the grass.",
    ),
    short(
        "ch, j and y",
        "Each child chose a chair near the kitchen. George enjoys a large orange juice in July. Did you use the yellow \
         jacket yesterday? The judge changed the charge after the jury joined in. Which cheese would you choose for \
         lunch? You could join the gym just across the bridge. Young engineers often manage projects in the village. \
         Watch the match, then catch the coach to the beach.",
    ),
    short(
        "Endings: -ed and -s",
        "She walked to work and stopped at the shops. He needed the tickets and wanted the seats. They played three games \
         and stayed for the prizes. The teacher asked us what we had learned. It rains for weeks, and the roads get \
         washed away. He watches films, reads books and writes letters. We missed the buses and waited for the trains. \
         The dogs barked, the cats jumped, and the birds escaped.",
    ),
    short(
        "h, and letters that are silent",
        "He hopes to have a whole hour at home. Her husband has heard how hard it was. Who knows the answer to the \
         writer's question? I honestly thought the island was half empty. The knight climbed the castle wall on Wednesday \
         night. Listen to the calm sound of the autumn wind. Whose handbag is hanging behind the heavy door? She could \
         not have known that he would write.",
    ),
    short(
        "p, t and k",
        "Peter put the paper on top of the table. Take two cups of tea to the kitchen, please. Can you keep the car keys \
         in your coat pocket? The potatoes cost ten pounds at the corner market. Tell Kate to pick a time and a place. \
         Park the truck close to the back of the store. A pink ticket and a paper cup lay on the carpet. Pack the camera, \
         the tent and a couple of towels.",
    ),
    short(
        "The ends of words",
        "The bag was big, but the back of it was black. He had a bad cold and a bit of a cough. I need a cab to the club \
         at five past five. Leave the bed made and the dog fed. She rides the bus and writes on the way. Have a piece of \
         cheese, or some peas and rice. The bridge is wide, and the light is white. Use the wide road, not the one with \
         the white house.",
    ),
    short(
        "n, m and ng",
        "The singer sang a long song in the spring. Thin men were thinking about the same thing. Bring the ring along \
         when you come this evening. The sun shone on the stone wall all morning. I am running late, and the meeting is \
         beginning. Nothing is wrong with the young man's hand. Hang the long curtains in the dining room. Some of them \
         swim, and some of them sing.",
    ),
    short(
        "Word stress",
        "I will record the meeting and send you the record. They present the present to the president at seven. The \
         photograph was taken by a famous photographer. We need to produce more local produce this year. The economy \
         grows, but the economics are not simple. Please contact me if the contract is incomplete. The content of the \
         report made nobody content. An object on the road gave us a reason to object.",
    ),
    short(
        "Numbers, dates and times",
        "The meeting starts at a quarter past nine on the thirteenth. Thirty people came, but only thirteen stayed until \
         the end. It costs fifteen dollars, not fifty, and that is final. She was born on the twenty-third of February, \
         nineteen ninety. Call me at half past three or at ten to four. The fourth and the fifth floors are closed until \
         the sixth. We sold eighteen hundred units in the first three months. Two thirds of the budget went on the last \
         third of the work.",
    ),
    short(
        "Linking words together",
        "Pick it up and put it on a table. Turn it off, and then turn it on again. I am out of time, and so are all of \
         us. Can I have a look at it in an hour? Come on in, and sit on any of the chairs. It is an old idea, but it is a \
         good one. Take a bit of it and leave all of the rest. What are you up to at the end of April?",
    ),
    short(
        "Clusters of consonants",
        "The strong string stretched straight across the street. She asked for the sixth text, and then the twelfth. \
         Splash the plants, and scrub the steps and the floors. Three months of strict tests left us with strengths. The \
         crisp crust cracked when I spread the fresh cream. Scripts and prompts are kept next to the desks. He risks his \
         wrists when he lifts such huge trunks. Spring brings bright blossoms and sudden thunderstorms.",
    ),
    classic(
        "Pangrams and warm-ups",
        "The quick brown fox jumps over the lazy dog. Pack my box with five dozen liquor jugs. How vexingly quick daft \
         zebras jump. The five boxing wizards jump quickly. Sphinx of black quartz, judge my vow. How now, brown cow? The \
         lips, the teeth, the tip of the tongue. Unique New York, unique New York, you know you need unique New York.",
    ),
    classic(
        "Tongue twisters: s and sh",
        "She sells seashells by the seashore. The shells she sells are seashells, I am sure. Six slippery snails slid \
         slowly seaward. The sixth sick sheikh's sixth sheep is sick. Sister Susie is sewing shirts for soldiers. I saw \
         Susie sitting in a shoeshine shop. Selfish shellfish, selfish shellfish, selfish shellfish. Seven slick snakes \
         slowly slid south.",
    ),
    classic(
        "Tongue twisters: p, b and k",
        "Peter Piper picked a peck of pickled peppers. A peck of pickled peppers Peter Piper picked. Betty Botter bought \
         some butter, but she said the butter's bitter. A big black bug bit a big black bear. A proper copper coffee pot. \
         Toy boat, toy boat, toy boat. Can you can a can as a canner can can a can? How can a clam cram in a clean cream \
         can?",
    ),
    classic(
        "Tongue twisters: r, l and w",
        "Red lorry, yellow lorry, red lorry, yellow lorry. Round the rugged rocks the ragged rascal ran. Truly rural, \
         truly rural, truly rural. How much wood would a woodchuck chuck if a woodchuck could chuck wood? Which witch is \
         which? Red leather, yellow leather, red leather, yellow leather. Eleven benevolent elephants. Whether the \
         weather be cold, or whether the weather be hot, we'll weather the weather, whatever the weather, whether we like \
         it or not.",
    ),
    classic(
        "Tongue twisters: th and f",
        "Three free throws, three free throws, three free throws. Fred fed Ted bread, and Ted fed Fred bread. Thin \
         sticks, thick bricks. I thought a thought, but the thought I thought was not the thought I thought I thought. \
         Theophilus Thistle, the successful thistle sifter, sifted a sieve full of unsifted thistles. Lesser leather \
         never weathered wetter weather better. Fuzzy Wuzzy was a bear, Fuzzy Wuzzy had no hair. Moses supposes his \
         toeses are roses, but Moses supposes erroneously.",
    ),
    classic(
        "The North Wind and the Sun",
        "The North Wind and the Sun were arguing about which of them was the stronger. Just then a traveller came along \
         the road, wrapped in a warm cloak. They agreed that whoever first made the traveller take his cloak off should \
         be called the stronger. The North Wind blew as hard as he could, but the harder he blew, the more tightly the \
         traveller pulled the cloak around him. At last the North Wind gave up. Then the Sun shone out warmly, and the \
         traveller took off his cloak at once. So the North Wind had to admit that the Sun was the stronger of the two.",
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
    everyday(
        "The morning standup",
        "Yesterday I finished the change to the login page and sent it for review. Today I am going to look at the slow \
         report that people complained about last week. I have one question for the team: does anybody know who owns the \
         old export job? It failed twice during the night, and I could not find a name next to it. Nothing is blocking me \
         at the moment. If the report takes longer than a day, I will say so tomorrow.",
    ),
    everyday(
        "Reviewing someone's work",
        "Thank you for sending this over so quickly. I read through all of it this morning, and the main idea works well. \
         There are two places where I got lost, and I have marked them in the text. The first is the name of the \
         function, which says one thing and does another. The second is the test at the end, which passes even when the \
         result is wrong. Could you have another look at those two? Everything else is ready to go.",
    ),
    everyday(
        "Giving feedback",
        "I wanted to tell you how the presentation went from where I was sitting. The opening was clear, and everybody \
         understood why the project matters. In the middle you moved through the numbers very fast, and I think some \
         people could not keep up. Next time, try showing one number at a time and saying what it means. The questions at \
         the end were handled really well. You stayed calm, and you were honest when you did not know the answer.",
    ),
    everyday(
        "Disagreeing politely",
        "I see why you would choose that approach, and it would certainly be the fastest one. My worry is what happens \
         six months from now, when the data is ten times larger. We tried something similar two years ago, and it had to \
         be rewritten within a year. Could we spend one more day comparing it with the other option? If the numbers say I \
         am wrong, I will happily go with your plan. I would rather lose a day now than a month later.",
    ),
    everyday(
        "Asking what somebody meant",
        "Sorry, could I stop you there for a second? I want to be sure I understood the last part. When you say the \
         service is ready, do you mean that it is finished or that it can be tested? Those are different things for my \
         team. If it can only be tested, we should wait before we tell the customer. Would you mind saying which one it \
         is?",
    ),
    everyday(
        "An update for a manager",
        "Here is where we are at the end of the second week. The first of the three parts is finished and already in use. \
         The second part is about half done, and it is going better than we expected. The third part worries me, because \
         it depends on another team that has not started yet. I have asked them for a date, and I should have an answer \
         on Monday. Apart from that, we are on time and within the budget.",
    ),
    everyday(
        "Welcoming a new colleague",
        "Welcome to the team, and thank you for joining us. This first week is mostly for reading, listening and asking \
         questions. Nobody expects you to change anything before you know how things work here. Your laptop should arrive \
         this afternoon, and Maria will help you set it up. We eat lunch together on Thursdays, and you are very welcome \
         to come. If anything is unclear, just ask whoever is sitting next to you.",
    ),
    everyday(
        "Presenting results",
        "I would like to show you what we learned from the last three months. We changed the first page of the \
         application, and more people now finish what they start. The share went up from sixty percent to almost seventy. \
         That may not sound like much, but it means several thousand more orders every week. The change cost us about two \
         weeks of work. On the next page you can see which part of it made the biggest difference.",
    ),
    everyday(
        "A call with a customer",
        "Thank you for taking the time to talk to us today. I understand that the last update caused problems for your \
         team, and I am sorry about that. We found the reason on Tuesday, and a fix has been running since Wednesday \
         evening. Could you tell me whether things look normal on your side now? If they do not, I would like to stay on \
         the call while we check together. We will also send you a short written summary by the end of the week.",
    ),
    everyday(
        "Saying no",
        "I would really like to help with this, but I cannot take it on this month. My team is already working on two \
         things that have to be finished before the holidays. If I said yes, one of them would be late, and that would \
         not be fair to anybody. What I can do is look at your plan and tell you what I think. I could also suggest \
         someone who has done this kind of work before. Would either of those be useful?",
    ),
    everyday(
        "Before the meeting starts",
        "Good morning, how was your weekend? We went to see my parents, who live about two hours away. The weather was \
         awful on Saturday, so we stayed in and cooked all day. On Sunday it cleared up, and we walked along the river \
         with the dog. I think we are still waiting for two people. Shall we give them another minute before we begin?",
    ),
    everyday(
        "Planning a trip",
        "We are thinking of going to the mountains for a week in August. The train takes about five hours, and there is a \
         bus from the station to the village. I have found a small house with three bedrooms and a view of the valley. It \
         is a little more expensive than the hotel, but we could cook for ourselves. The only question is whether to book \
         now or wait for a better price. What do you think we should do?",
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
    dense(
        "A security review",
        "The assessment identified four vulnerabilities, two of which were classified as critical. Both critical issues \
         originated in the authorization layer, where privileges were verified inconsistently across services. An \
         unauthenticated request could, under specific circumstances, retrieve confidential configuration values. We \
         recommend immediately rotating the affected credentials and subsequently introducing centralized verification. \
         The remaining weaknesses are comparatively insignificant, although they should nevertheless be addressed during \
         the next quarterly maintenance.",
    ),
    dense(
        "A statistical result",
        "The experimental group demonstrated a statistically significant improvement over the control group. \
         Specifically, the average completion time decreased by approximately seventeen percent, with a confidence \
         interval of plus or minus three. However, the distribution was considerably skewed, which suggests that a \
         minority of participants benefited disproportionately. When those outliers were excluded, the difference \
         remained measurable but was noticeably smaller. Consequently, we hesitate to generalize the conclusion without \
         replicating the experiment on an independent sample.",
    ),
    dense(
        "An architecture decision",
        "After considerable deliberation, we decided against decomposing the application into independently deployable \
         services. The anticipated flexibility would have been outweighed by the operational complexity of coordinating \
         distributed transactions. Instead, we are restructuring the existing codebase into clearly separated modules \
         with explicitly documented interfaces. This preserves the simplicity of a single deployment while substantially \
         reducing unintended dependencies. Should the organization quadruple in size, the modular boundaries will make a \
         subsequent separation relatively straightforward.",
    ),
    dense(
        "A company policy",
        "Employees are entitled to twenty-five days of annual leave, exclusive of public holidays. Requests exceeding \
         five consecutive days require written authorization from the immediate supervisor at least three weeks \
         beforehand. Unused entitlement may be transferred to the subsequent calendar year, provided that it does not \
         exceed ten days. In exceptional circumstances, the organization reserves the right to reschedule previously \
         approved absences. Any disagreement regarding the interpretation of this policy shall be referred to the \
         personnel department.",
    ),
    dense(
        "A scientific summary",
        "Photosynthesis is the biochemical process through which plants transform sunlight, water and carbon dioxide into \
         carbohydrates. Chlorophyll molecules absorb predominantly red and blue wavelengths, which explains the \
         characteristic green appearance of vegetation. The reaction simultaneously releases oxygen into the atmosphere \
         as an incidental product. Researchers are currently investigating whether artificially enhanced photosynthesis \
         could significantly increase agricultural productivity. Preliminary experiments with genetically modified \
         tobacco plants have yielded approximately twenty percent more biomass.",
    ),
    dense(
        "A financial report",
        "Consolidated revenue increased by eleven percent compared with the corresponding quarter of the previous year. \
         Profitability, however, deteriorated slightly because of extraordinary expenditures associated with the \
         reorganization. Excluding those nonrecurring items, the operating margin would have reached approximately \
         eighteen percent. Unfavourable currency fluctuations reduced the reported earnings by a further two million. \
         Management nevertheless reaffirmed its expectations for the full financial year and anticipates accelerated \
         growth internationally.",
    ),
    dense(
        "A medical explanation",
        "Hypertension, commonly known as high blood pressure, frequently develops without any noticeable symptoms. \
         Persistently elevated pressure gradually damages the arteries and substantially increases the probability of \
         cardiovascular complications. Physicians therefore recommend regular measurements, particularly for individuals \
         with a hereditary predisposition. Moderate physical exercise, reduced sodium consumption and sufficient sleep \
         are remarkably effective preventive measures. Where these adjustments prove inadequate, appropriate medication \
         is typically prescribed and periodically reevaluated.",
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
    short(
        "c, z, g and d",
        "La cerveza de Zaragoza cuesta cinco euros. El gato de Gabriela juega en el jardín. Todos los días ha estado \
         cansado al mediodía. Cada ciudad tiene su mercado y su catedral. ¿Dónde has dejado el dinero de la comida? \
         Hablamos de verdad con toda la libertad del mundo. El agua del lago está helada en agosto. Dime si el médico ha \
         llegado ya a la clínica.",
    ),
    classic(
        "Trabalenguas",
        "Tres tristes tigres tragaban trigo en un trigal. El perro de San Roque no tiene rabo porque Ramón Ramírez se lo \
         ha cortado. Pablito clavó un clavito. ¿Qué clavito clavó Pablito? Como poco coco como, poco coco compro. Pepe \
         Pecas pica papas con un pico. Erre con erre, cigarro; erre con erre, barril.",
    ),
    everyday(
        "The plan for the week",
        "Esta mañana nos reunimos para hablar del plan de la semana. Había tres cosas en la lista: la versión que \
         entregamos el jueves, la revisión que todavía está pendiente y un problema con la búsqueda que nadie ha sabido \
         explicar. Creo que las dos primeras son fáciles. La tercera me preocupa, porque solo aparece cuando varias \
         personas usan la misma pantalla a la vez. Hemos decidido medirlo antes de cambiar nada.",
    ),
    everyday(
        "Asking for help",
        "¿Puedo pedirte un favor? Llevo desde ayer mirando este error y no consigo avanzar. El servicio funciona bien con \
         archivos pequeños, pero con los grandes se detiene a la mitad y no dice nada. Al principio pensé que era la red. \
         Después miré la memoria, y tampoco era eso. ¿Tendrías media hora esta tarde para verlo conmigo?",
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
    dense(
        "An estimate",
        "Estimar el esfuerzo con precisión es notoriamente difícil, sobre todo cuando los requisitos siguen \
         evolucionando. Nuestro cálculo preliminar sugería aproximadamente catorce semanas, con una probabilidad cercana \
         al setenta por ciento. Posteriormente, los especialistas en infraestructura identificaron tres dependencias \
         adicionales. Siendo realistas, deberíamos comunicar un intervalo y no una cifra única: entre dieciséis y \
         veintidós semanas. Cualquier cosa más estrecha sería estadísticamente indefendible.",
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
    short(
        "é and è, and endings that are not said",
        "Les élèves répètent la même scène chaque semaine. Il est allé chez le médecin avant le dîner. Mes parents \
         habitent près de la rivière depuis longtemps. Elle préfère le café très chaud avec du lait. Vous avez acheté \
         trop de fruits et de légumes. Le premier train part tôt, le dernier très tard. Ces petits enfants sont contents \
         de leurs cadeaux. Je me lève de bonne heure quand le temps est beau.",
    ),
    classic(
        "Virelangues",
        "Les chaussettes de l'archiduchesse sont-elles sèches, archisèches ? Un chasseur sachant chasser doit savoir \
         chasser sans son chien. Si six scies scient six cyprès, six cents scies scient six cents cyprès. Trois tortues \
         trottaient sur un trottoir très étroit. Je veux et j'exige d'exquises excuses. Ton thé t'a-t-il ôté ta toux ?",
    ),
    everyday(
        "The plan for the week",
        "Ce matin, l'équipe s'est réunie pour parler du programme de la semaine. Il y avait trois points sur la liste : \
         la version que nous livrons jeudi, la relecture qui attend toujours, et un problème de recherche que personne \
         n'a su expliquer. Je pense que les deux premiers sont faciles. Le troisième m'inquiète, parce qu'il n'apparaît \
         que lorsque plusieurs personnes utilisent le même écran en même temps. Nous avons décidé de le mesurer avant de \
         changer quoi que ce soit.",
    ),
    everyday(
        "Asking for help",
        "Est-ce que je peux te demander un service ? Je regarde cette erreur depuis hier et je n'avance pas. Le service \
         fonctionne bien avec les petits fichiers, mais avec les gros il s'arrête au milieu sans rien dire. Au début, \
         j'ai pensé que c'était le réseau. Ensuite j'ai surveillé la mémoire, et ce n'était pas ça non plus. Est-ce que \
         tu aurais une demi-heure cet après-midi pour regarder avec moi ?",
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
    dense(
        "An estimate",
        "Estimer l'effort avec précision est notoirement difficile, surtout lorsque les exigences évoluent encore. Notre \
         calcul préliminaire suggérait environ quatorze semaines, avec une probabilité d'à peu près soixante-dix pour \
         cent. Par la suite, les spécialistes de l'infrastructure ont identifié trois dépendances supplémentaires. Pour \
         être réalistes, nous devrions communiquer un intervalle plutôt qu'un chiffre unique : entre seize et vingt-deux \
         semaines. Toute fourchette plus étroite serait statistiquement indéfendable.",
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
    short(
        "z, s, sch and st",
        "Zehn Ziegen ziehen zusammen durch den Zoo. Die Sonne scheint schon seit sieben Stunden. Stefan steht an der \
         Straße und spricht mit Studenten. Unsere Schwester schreibt schöne Geschichten für Schüler. Zwei Katzen sitzen \
         ganz still auf dem Sofa. Bitte schließen Sie das Fenster, es zieht sehr. Am Samstag spielen wir zusammen Fußball \
         im Stadion. Der Zug nach Salzburg ist um sechs schon abgefahren.",
    ),
    classic(
        "Zungenbrecher",
        "Fischers Fritz fischt frische Fische, frische Fische fischt Fischers Fritz. Blaukraut bleibt Blaukraut und \
         Brautkleid bleibt Brautkleid. Zehn zahme Ziegen zogen zehn Zentner Zucker zum Zoo. Zwischen zwei \
         Zwetschgenzweigen zwitschern zwei Schwalben. Der Cottbuser Postkutscher putzt den Cottbuser Postkutschkasten. \
         Wenn Fliegen hinter Fliegen fliegen, fliegen Fliegen Fliegen nach.",
    ),
    everyday(
        "The plan for the week",
        "Heute Morgen hat sich das Team getroffen, um über den Plan für die Woche zu sprechen. Drei Dinge standen auf \
         der Liste: die Version, die wir am Donnerstag ausliefern, die Prüfung, die noch wartet, und ein Problem mit der \
         Suche, das niemand erklären konnte. Ich glaube, die ersten beiden sind einfach. Das dritte macht mir Sorgen, \
         weil es nur auftritt, wenn mehrere Leute gleichzeitig dieselbe Ansicht benutzen. Wir haben beschlossen, es zu \
         messen, bevor wir etwas ändern.",
    ),
    everyday(
        "Asking for help",
        "Darf ich dich um einen Gefallen bitten? Ich schaue mir diesen Fehler seit gestern an und komme nicht weiter. Der \
         Dienst läuft gut mit kleinen Dateien, aber bei größeren bleibt er mittendrin stehen und sagt nichts. Zuerst \
         dachte ich, es liegt am Netzwerk. Dann habe ich den Speicher beobachtet, und das war es auch nicht. Hättest du \
         heute Nachmittag eine halbe Stunde Zeit, um es dir mit mir anzusehen?",
    ),
    dense(
        "An incident",
        "Obwohl die Architektur gründlich geprüft worden war, zeigte die sechste Version eine unerwartete Schwachstelle \
         im Authentifizierungsdienst. Besonders beunruhigend war die Schwankung der Antwortzeiten: durchschnittlich \
         dreihundertdreißig Millisekunden, gelegentlich jedoch mehrere Tausend. Die Ingenieure stellten die Umstände \
         absichtlich in einer abgeschotteten Umgebung nach, bevor sie etwas Unumkehrbares empfahlen. Schließlich erwies \
         sich die Erklärung als überraschend einfach: Ein Konfigurationsparameter war versehentlich verdoppelt worden.",
    ),
    dense(
        "An estimate",
        "Den Aufwand genau zu schätzen ist bekanntermaßen schwierig, besonders wenn sich die Anforderungen noch \
         entwickeln. Unsere vorläufige Berechnung ergab ungefähr vierzehn Wochen, mit einer Wahrscheinlichkeit von etwa \
         siebzig Prozent. Anschließend entdeckten die Infrastrukturspezialisten drei zusätzliche Abhängigkeiten. \
         Realistischerweise sollten wir daher eine Spanne nennen und keine einzelne Zahl: zwischen sechzehn und \
         zweiundzwanzig Wochen. Alles Engere wäre statistisch nicht zu rechtfertigen.",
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
    short(
        "c, g and sc before e and i",
        "La cena comincia alle cinque in centro. Giorgio gioca a calcio ogni giovedì. Conosci il pesce che cucina lo zio? \
         I gelati di questa città piacciono a tutti gli amici. Cerchiamo una chiave piccola per la macchina. La scienza e \
         la coscienza non sempre si incontrano. Mangiamo gli gnocchi con il sugo di funghi. A giugno andiamo in spiaggia \
         con gli zaini leggeri.",
    ),
    classic(
        "Scioglilingua",
        "Trentatré trentini entrarono a Trento, tutti e trentatré trotterellando. Sopra la panca la capra campa, sotto la \
         panca la capra crepa. Apelle, figlio di Apollo, fece una palla di pelle di pollo. Tre tigri contro tre tigri. \
         Sul tagliere l'aglio taglia, non tagliare la tovaglia. Porta aperta per chi porta, chi non porta parta pure.",
    ),
    everyday(
        "The plan for the week",
        "Stamattina la squadra si è riunita per parlare del piano della settimana. C'erano tre cose nell'elenco: la \
         versione che consegniamo giovedì, la revisione che sta ancora aspettando e un problema con la ricerca che \
         nessuno ha saputo spiegare. Penso che le prime due siano facili. La terza mi preoccupa, perché compare soltanto \
         quando più persone usano la stessa schermata nello stesso momento. Abbiamo deciso di misurarlo prima di \
         cambiare qualsiasi cosa.",
    ),
    everyday(
        "Asking for help",
        "Posso chiederti un favore? Guardo questo errore da ieri e non riesco ad andare avanti. Il servizio funziona bene \
         con i file piccoli, ma con quelli grandi si ferma a metà e non dice niente. All'inizio ho pensato che fosse la \
         rete. Poi ho controllato la memoria, e non era nemmeno quella. Avresti mezz'ora questo pomeriggio per guardarlo \
         insieme a me?",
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
    dense(
        "An estimate",
        "Stimare lo sforzo con precisione è notoriamente difficile, soprattutto quando i requisiti sono ancora in \
         evoluzione. Il nostro calcolo preliminare suggeriva circa quattordici settimane, con una probabilità di circa il \
         settanta per cento. Successivamente, gli specialisti dell'infrastruttura hanno individuato tre dipendenze \
         aggiuntive. Realisticamente, quindi, dovremmo comunicare un intervallo anziché una singola cifra: tra sedici e \
         ventidue settimane. Qualsiasi stima più ristretta sarebbe statisticamente indifendibile.",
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
    short(
        "s, z, x and ch, and l at the end",
        "O Brasil é um país tropical e muito grande. A casa azul fica perto da praça central. O chefe chegou cedo e \
         fechou a caixa. As crianças gostam de chocolate e de suco de laranja. Eu acho que o exame de hoje foi difícil. \
         Zé trouxe dez peixes frescos do mercado. O hotel tem um jardim legal e um sol maravilhoso. Vocês vão viajar de \
         avião ou de carro?",
    ),
    classic(
        "Trava-línguas",
        "O rato roeu a roupa do rei de Roma. Três pratos de trigo para três tigres tristes. A aranha arranha a rã, a rã \
         arranha a aranha. O peito do pé de Pedro é preto. Sabia que o sabiá sabia assobiar? Bagre branco, branco bagre.",
    ),
    everyday(
        "The plan for the week",
        "Hoje de manhã a equipe se reuniu para conversar sobre o plano da semana. Havia três coisas na lista: a versão \
         que entregamos na quinta-feira, a revisão que ainda está esperando e um problema com a busca que ninguém soube \
         explicar. Acho que as duas primeiras são fáceis. A terceira me preocupa, porque só aparece quando várias \
         pessoas usam a mesma tela ao mesmo tempo. Decidimos medir antes de mudar qualquer coisa.",
    ),
    everyday(
        "Asking for help",
        "Posso te pedir um favor? Estou olhando para este erro desde ontem e não consigo avançar. O serviço funciona bem \
         com arquivos pequenos, mas com os grandes ele para no meio e não diz nada. No começo, pensei que fosse a rede. \
         Depois observei a memória, e também não era isso. Você teria meia hora hoje à tarde para ver isso comigo?",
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
    dense(
        "An estimate",
        "Estimar o esforço com precisão é notoriamente difícil, principalmente quando os requisitos ainda estão \
         evoluindo. Nosso cálculo preliminar sugeria aproximadamente catorze semanas, com uma probabilidade de cerca de \
         setenta por cento. Posteriormente, os especialistas em infraestrutura identificaram três dependências \
         adicionais. Sendo realistas, deveríamos comunicar um intervalo em vez de um único número: entre dezesseis e \
         vinte e duas semanas. Qualquer coisa mais estreita seria estatisticamente indefensável.",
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
    short(
        "р and л, ц and ч",
        "Рано утром река была спокойной и прозрачной. Лариса любит лилии и белые ландыши. Молоко и хорошая погода делают \
         утро добрым. Через четыре часа начнётся вечерний концерт. Отец купил цветы и целую корзину яиц. Учитель часто \
         читает нам чудесные рассказы. Корабль медленно плыл вдоль холодного берега. Говорите, пожалуйста, чуть громче и \
         не торопитесь.",
    ),
    classic(
        "Скороговорки",
        "Карл у Клары украл кораллы, а Клара у Карла украла кларнет. Шла Саша по шоссе и сосала сушку. На дворе трава, на \
         траве дрова. От топота копыт пыль по полю летит. Ехал Грека через реку, видит Грека, в реке рак. Четыре \
         чёрненьких чумазеньких чертёнка чертили чёрными чернилами чертёж.",
    ),
    everyday(
        "The plan for the week",
        "Сегодня утром команда собралась, чтобы обсудить план на неделю. В списке было три пункта: версия, которую мы \
         выпускаем в четверг, проверка, которая всё ещё ждёт, и проблема с поиском, которую никто не смог объяснить. \
         Думаю, первые два пункта простые. Третий меня беспокоит, потому что он проявляется только тогда, когда \
         несколько человек одновременно работают с одним экраном. Мы решили сначала всё измерить, а потом уже что-то \
         менять.",
    ),
    everyday(
        "Asking for help",
        "Можно попросить тебя об одолжении? Я со вчерашнего дня смотрю на эту ошибку и никак не продвинусь. Сервис хорошо \
         работает с маленькими файлами, а на больших останавливается посередине и ничего не сообщает. Сначала я подумал, \
         что дело в сети. Потом я проверил память, и это тоже не она. У тебя найдётся полчаса сегодня после обеда, чтобы \
         посмотреть вместе со мной?",
    ),
    dense(
        "An incident",
        "Хотя архитектуру тщательно проверили, шестая версия выявила неожиданную уязвимость в службе аутентификации. \
         Особенно тревожным было непостоянство времени ответа: в среднем триста тридцать миллисекунд, но иногда \
         несколько тысяч. Инженеры намеренно воспроизвели обстоятельства в изолированной среде, прежде чем рекомендовать \
         что-либо необратимое. В конце концов объяснение оказалось удивительно простым: один параметр конфигурации был \
         случайно продублирован.",
    ),
    dense(
        "An estimate",
        "Точно оценить трудозатраты, как известно, сложно, особенно когда требования продолжают меняться. Наш \
         предварительный расчёт давал примерно четырнадцать недель с вероятностью около семидесяти процентов. Позже \
         специалисты по инфраструктуре обнаружили три дополнительные зависимости. Поэтому реалистичнее назвать интервал, \
         а не одно число: от шестнадцати до двадцати двух недель. Более узкая оценка была бы статистически \
         необоснованной.",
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
        format!("I am practicing my {name} pronunciation by reading aloud. Write a text in {name} for me to read."),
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
    fn a_sound_leads_to_the_reading_written_for_it() {
        for (title, sounds) in LEANS_ON {
            for sound in *sounds {
                let reading = for_sound(Language::English, sound).map(|at| of(Language::English)[at].title);
                assert_eq!(reading, Some(*title), "{sound}");
            }
        }
        assert_eq!(for_sound(Language::English, "ʒ"), None, "no reading leans on it");
        assert_eq!(for_sound(Language::German, "s"), None);
    }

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
        assert!(prompt_text.starts_with("I am practicing my English pronunciation by reading aloud. Write a text in English for me to read."));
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
