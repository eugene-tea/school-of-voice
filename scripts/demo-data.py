#!/usr/bin/env python3
"""Makes a data folder of made-up speech, for screenshots and demonstrations: nobody's own
words are in a picture of it.

The speech is said by one of the Mac's English voices, with a learner's usual slips written
into some words ("sink" for "think", "wersion" for "version"), fewer of them from week to
week. It goes through the app's own run: each recording is put into the folder as a clip
(`school-of-voice import`) and the real engines transcribe and score it
(`school-of-voice nightly`), so the windows show what the engines made of it. Three
things are then written by hand, as the app would have written them: a few words get days
of practice and a bookmark, which are a person's own doing; and each day is rated as a
learner's would be (`WEEKS`, `DIP`), since a voice made by a program has no accent and is at 100
every day, and a person's weeks are not that even. A short text is read into the Practice page
twice, yesterday and a quarter of an hour ago (`PRACTICE`). Some clips of today are left
waiting to be scored.

    scripts/demo-data.py FOLDER [--days 21] [--voice Daniel] [--waiting 3] [--speaker COMMAND]

The Mac's voices may not be published as sound (Apple's licence for macOS): their
recordings are for pictures. For a demonstration that is heard, --speaker names a command
that says the lines in a voice that may be: it is run once, with {lines} standing for a
file of one recording's words a line, and {folder} for where it leaves 01.wav, 02.wav and
so on, one for each line.

    scripts/demo-data.py FOLDER --speaker 'my-voice -f {lines} --lines -o {folder}'

FOLDER must be new, or one this script made (it is emptied first). The engines must be
installed in the usual data folder; nothing is read from or written to that folder besides.
Then, to look at it:

    SCHOOL_OF_VOICE_HOME=FOLDER SCHOOL_OF_VOICE_ENGINES=<the engines folder> make run
"""

import argparse
import datetime
import os
import pathlib
import random
import shutil
import sqlite3
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
REAL = pathlib.Path.home() / "Library/Application Support/School of Voice"
MARK = ".demo"

# A word a learner slips on is written {as it is meant|as it is said|the habit it is of}.
# The transcriber writes the word that was meant, and the engine hears how it was said.
SENTENCES = [
    "I {think|sink|th} we should move this function into its own module.",
    "Open the settings file and change the default {value|walue|v}.",
    "The tests pass on my machine, but the build fails on the {server|serwer|v}.",
    "Let me check the logs before we try {anything|anysing|th} else.",
    "We need a smaller change that is easier to {review|rewiew|v}.",
    "Rename the {variable|wariable|v} so the code reads better.",
    "This {version|wersion|v} {works|vorks|w}, although it is {three|sree|th} times slower than the old one.",
    "Please write a short summary of what changed and why.",
    "The {method|mesod|th} returns nothing when the list is empty.",
    "Run the whole suite again and tell me which test is slow.",
    "I {thought|sought|th} the cache was cleared after every request.",
    "Walk {through|srough|th} the error handler and add a message for each case.",
    "Keep the old behaviour behind a flag until next {week|veek|w}.",
    "Add a comment that explains why the timeout is so long.",
    "The {window|vindow|w} should remember its size and where it was.",
    "Split the file in two, one part for reading and one for writing.",
    "{Thanks|Sanks|th}, that fixed the problem on my side.",
    "Can you show me the difference between the two branches?",
    "Make the button a little wider and move it to the right.",
    "It {works|vorks|w} now, but I do not understand why it failed before.",
    "{Both|Bose|th} services read the same table, so the lock has to be shared.",
    "Give it {three|sree|th} retries before it reports a failure.",
    "The numbers look right for this {month|monse|th}, and wrong for the last one.",
    "Use the newer library, it is {very|wery|v} well documented.",
    "Let us agree on the names first, and then write the code.",
    "Remove the dead code, {nothing|nosing|th} calls it any more.",
    "The page loads fast, and the search is still too slow.",
    "Put the {values|walues|v} in a table so that we can compare them.",
    "I will send the notes after the meeting, as {we|ve|w} agreed.",
    "Who owns this service, and who should {review|rewiew|v} the change?",
    "The plan is fine, I only worry about the {third|sird|th} step.",
    "Start with the simple case and leave the rest for tomorrow.",
    "Check that the {version|wersion|v} in the lock file is the one we tested.",
    "That is a good point, let me {think|sink|th} about it for a minute.",
    "The report should open on the day that was scored last.",
    "Ask the team {whether|vether|w} the old format is still in use.",
    "Every request goes {through|srough|th} the same queue, in order.",
    "Read the file once, and keep the result in memory.",
    "The {method|mesod|th} is long, and most of it handles one rare case.",
    "Tell me when the build is done and I will try it again.",
    "Do you {think|sink|th} the users {will|vill|w} notice the delay?",
    "Bump the {version|wersion|v} before you tag the release.",
    "Which {version|wersion|v} of the driver do {we|ve|w} ship to customers?",
    "There are {three|sree|th} places where the path is built by hand.",
    "This {method|mesod|th} needs a better name and a shorter body.",
    "I {think|sink|th} the {third|sird|th} option is the safest of the {three|sree|th}.",
    "{Nothing|Nosing|th} in the log explains the pause before the first request.",
    "Move the {values|walues|v} that never change into one file.",
]

# How often a slip of each habit is made on the oldest day and on the newest: a person at
# work on their speech, with the sound they practise most getting better fastest.
SLIPS = {"th": (0.85, 0.45), "v": (0.70, 0.25), "w": (0.50, 0.20)}
# Words that were practised: on which days before today, and what each day's tries came to.
PRACTISED = {
    "think": [(9, [0.58, 0.66]), (6, [0.71, 0.74, 0.80]), (3, [0.83]), (1, [0.86, 0.88])],
    "version": [(7, [0.64, 0.70]), (4, [0.78]), (2, [0.82, 0.85])],
    "three": [(5, [0.61, 0.69, 0.72]), (2, [0.77])],
    "method": [(3, [0.66, 0.73])],
}
# A practised word slips this much less often from its first day of practice on.
PRACTICE_HELPS = 0.45
# The engine's rating of a day, written after the scoring: by the week before today it is in,
# the newest first (older days have the last), and how far each day of the week is from that,
# Monday first. A native who talks has 0.82, which is the app's 100.
WEEKS = [0.74, 0.65, 0.61]
DAY = [0.01, -0.005, 0.015, 0.045, -0.01, -0.02, 0.0]
# A weekend off form: the rating of the last Friday, Saturday and Sunday before today, by
# the day of the week (Monday is 0). Every slip is made on those days.
DIP = {4: 0.66, 5: 0.59, 6: 0.62}
BOOKMARKS = ["think", "anything", "variable", "through"]
# What was read aloud into the Practice page, a line to a stretch: yesterday evening, and
# a quarter of an hour ago. It is kept as the app's own speech and counts for nothing in
# the Summary.
PRACTICE = [
    (1, [
        "The ferry leaves at nine, and the crossing takes about an hour.",
        "It is a rough crossing in {winter|vinter|w}, they say.",
        "We sat by the {window|vindow|w} and watched the harbour get smaller.",
        "{Nothing|Nosing|th} was open on the island except one small bakery.",
    ]),
    (0, [
        "The ferry leaves at nine, and the crossing takes about an hour.",
        "It is a rough crossing in winter, they say.",
        "We sat by the window and watched the harbour get smaller.",
        "{Nothing|Nosing|th} was open on the island except one small bakery.",
        "The bread was warm, and {worth|wors|th} every minute of the trip.",
        "On the way back the sea was calm and the {weather|wedder|th} had turned.",
    ]),
]
# The app's own name for what is said into it (`session::APP`).
OWN_APP = "dev.eugene.schoolofvoice"
# Where the speech was said: an editor, a terminal, an assistant.
APPS = ["com.microsoft.VSCode"] * 5 + ["com.apple.Terminal"] * 2 + ["com.anthropic.claudefordesktop"] * 3


def dips(today, days):
    """The days of the dip that are among the `days` up to `today`, each with its rating."""
    last_week = (today - datetime.timedelta(days=ago) for ago in range(1, min(days, 8)))
    return {day: DIP[day.weekday()] for day in last_week if day.weekday() in DIP}


def learners(today, days):
    """Every day before today with a learner's rating."""
    rated = {}
    for ago in range(1, days):
        day = today - datetime.timedelta(days=ago)
        rated[day] = WEEKS[min((ago - 1) // 7, len(WEEKS) - 1)] + DAY[day.weekday()]
    return rated | dips(today, days)


def rate(db, ratings):
    """Writes the days' ratings, and those of their clips, which their hours are made of."""
    for day, rating in ratings.items():
        row = db.execute("SELECT rating_sum, rated FROM day_totals WHERE date = ? AND language = 'en' AND engine = 'pronunciada'", (day.isoformat(),)).fetchone()
        if not row or not row[0]:
            continue
        down = rating * row[1] / row[0]
        db.execute("UPDATE day_totals SET rating_sum = rating_sum * ? WHERE date = ? AND language = 'en' AND engine = 'pronunciada'", (down, day.isoformat()))
        db.execute(
            "UPDATE clip_ratings SET rating_sum = rating_sum * ? WHERE engine = 'pronunciada' AND clip_id IN "
            "(SELECT id FROM clips WHERE local_date = ?)",
            (down, day.isoformat()),
        )


def say(sentence, day_share, days_ago, chance, off_form=False):
    """The sentence as it is said on a day: each slip made or not."""
    out, rest = [], sentence
    while "{" in rest:
        before, _, tail = rest.partition("{")
        inner, _, rest = tail.partition("}")
        meant, said, habit = inner.split("|")
        old, new = SLIPS[habit]
        often = old + (new - old) * day_share
        practice = PRACTISED.get(meant.lower())
        if practice and days_ago <= max(day for day, _ in practice):
            often *= PRACTICE_HELPS
        out += [before, said if off_form or chance.random() < often else meant]
    return "".join(out + [rest])


def speak(args, lines, scratch):
    """A recording of each of `lines`, as the app takes them: one channel, 16 kHz."""
    said = scratch / "said"
    said.mkdir()
    if args.speaker:
        (scratch / "lines.txt").write_text("\n".join(lines) + "\n")
        command = args.speaker.replace("{lines}", str(scratch / "lines.txt")).replace("{folder}", str(said))
        print(f"{len(lines)} recordings to be said by {args.speaker}", flush=True)
        subprocess.run(command, shell=True, check=True, stdout=subprocess.DEVNULL)
        by_number = {int(wav.stem): wav for wav in said.glob("*.wav") if wav.stem.isdigit()}
        if sorted(by_number) != list(range(1, len(lines) + 1)):
            raise SystemExit(f"error: the speaker left {len(by_number)} recordings for {len(lines)} lines")
    else:
        by_number = {}
        for number, line in enumerate(lines, 1):
            by_number[number] = said / f"{number}.aiff"
            subprocess.run(["say", "-v", args.voice, "-o", str(by_number[number]), line], check=True)
    spoken = []
    for number in range(1, len(lines) + 1):
        spoken.append(scratch / f"{number}.wav")
        subprocess.run(["afconvert", "-f", "WAVE", "-d", "LEI16@16000", "-c", "1", str(by_number[number]), str(spoken[-1])], check=True)
    return spoken


def run(binary, env, *args, quiet=False):
    done = subprocess.run([str(binary), *args], env=env, text=True, capture_output=quiet)
    if done.returncode != 0:
        raise SystemExit(f"error: school-of-voice {' '.join(args[:1])} failed" + (f"\n{done.stderr}" if quiet else ""))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("folder", type=pathlib.Path)
    parser.add_argument("--days", type=int, default=21, help="how many days of speech, today the last (21 at most)")
    parser.add_argument("--voice", default="Daniel", help="the English voice that speaks (see `say -v '?'`)")
    parser.add_argument("--speaker", help="a command that says the lines in place of the Mac's voice: {lines} is a file of them, {folder} where it leaves 01.wav, 02.wav ...")
    parser.add_argument("--waiting", type=int, default=3, help="clips of today left to be scored")
    parser.add_argument("--binary", type=pathlib.Path, default=ROOT / "target/debug/school-of-voice")
    parser.add_argument("--engines", type=pathlib.Path, default=REAL / "engines")
    parser.add_argument("--seed", type=int, default=7)
    args = parser.parse_args()

    folder = args.folder.expanduser().resolve()
    if folder == REAL.resolve() or REAL.resolve() in folder.parents:
        raise SystemExit("error: that is the app's own data folder; a demonstration gets one of its own")
    if folder.exists() and any(folder.iterdir()):
        if not (folder / MARK).is_file():
            raise SystemExit(f"error: {folder} is not empty and was not made by this script")
        shutil.rmtree(folder)
    if not args.binary.is_file():
        raise SystemExit(f"error: {args.binary} is missing; run cargo build first")
    if not (args.engines / "installed.json").is_file():
        raise SystemExit(f"error: the engines are not installed in {args.engines}")
    days = max(1, min(args.days, 21))
    folder.mkdir(parents=True, exist_ok=True)
    (folder / MARK).write_text("Made-up speech, written by scripts/demo-data.py. Emptied when it runs again.\n")

    env = dict(os.environ, SCHOOL_OF_VOICE_HOME=str(folder), SCHOOL_OF_VOICE_NO_PROMPT="1", SCHOOL_OF_VOICE_ENGINES=str(args.engines))
    chance = random.Random(args.seed)
    today = datetime.date.today()
    now = datetime.datetime.now()

    off_form = dips(today, days)
    # What is said, worked out before any of it is spoken: a speaker says it all in one go.
    scored, waiting = [], []
    for ago in range(days - 1, -1, -1):
        day = today - datetime.timedelta(days=ago)
        share = 1.0 if days == 1 else 1.0 - ago / (days - 1)
        # More is said in the week the list is made of; a weekend day has less.
        count = (8 if ago < 7 else 4) - (2 if day.weekday() >= 5 else 0)
        for minute in sorted(chance.sample(range(9 * 60, 17 * 60 + 30), count)):
            when = datetime.datetime.combine(day, datetime.time(minute // 60, minute % 60))
            if when > now:
                continue
            sentences = chance.sample(SENTENCES, chance.choice([2, 3, 3]))
            said = " ".join(say(sentence, share, ago, chance, day in off_form) for sentence in sentences)
            scored.append((said, when, chance.choice(APPS)))
    for ago, lines in PRACTICE:
        if ago >= days:
            continue
        # A line a minute: the page's chart has a bar for each minute of a session.
        first = now - datetime.timedelta(minutes=15) if ago == 0 else datetime.datetime.combine(today - datetime.timedelta(days=ago), datetime.time(18, 40))
        for index, line in enumerate(lines):
            when = first + datetime.timedelta(minutes=index)
            if when.date() == first.date() and when < now:
                # Yesterday's slips are made, and most of today's are not: a second reading.
                scored.append((say(line, 1.0, 0, chance, off_form=ago > 0), when, OWN_APP))
    for index in range(args.waiting):
        when = now - datetime.timedelta(minutes=5 + 11 * (args.waiting - index))
        if when.date() == today:
            waiting.append((" ".join(say(sentence, 1.0, 0, chance) for sentence in chance.sample(SENTENCES, 2)), when, chance.choice(APPS)))

    with tempfile.TemporaryDirectory() as scratch:
        scratch = pathlib.Path(scratch)
        spoken = speak(args, [text for text, _, _ in scored + waiting], scratch)

        def record(clip, wav):
            _, when, app = clip
            # The folder keeps its recordings as long as the app lets anyone: the days are the demonstration.
            run(args.binary, env, "import", str(wav), when.strftime("%Y-%m-%dT%H:%M"), app, "21", quiet=True)

        for clip, wav in zip(scored, spoken):
            record(clip, wav)
        print(f"{len(scored)} clips said by {args.speaker or args.voice} over {days} days; scoring them", flush=True)
        run(args.binary, env, "nightly")
        for clip, wav in zip(waiting, spoken[len(scored):]):
            record(clip, wav)

    # Practice and bookmarks are a person's own doing, which no run makes: they are written
    # as the app writes them (crates/core/src/history.rs, `record_try`; the bookmarks table).
    db = sqlite3.connect(folder / "coach.db")
    with db:
        rate(db, learners(today, days))
        for word, practice in PRACTISED.items():
            for ago, ratings in practice:
                if ago >= days:
                    continue
                date = (today - datetime.timedelta(days=ago)).isoformat()
                for rating in ratings:
                    db.execute(
                        "INSERT INTO word_days (date, language, engine, word, tries, rating_sum, best, last) "
                        "VALUES (?1, 'en', 'pronunciada', ?2, 1, ?3, ?3, ?3) "
                        "ON CONFLICT (date, language, engine, word) DO UPDATE SET tries = tries + 1, "
                        "rating_sum = rating_sum + ?3, best = MAX(COALESCE(best, ?3), ?3), last = ?3",
                        (date, word, rating),
                    )
        # Last looked at some days ago: the window opens on the week, where a day would
        # show the few hours of today.
        looked = (today - datetime.timedelta(days=4)).isoformat()
        db.execute("UPDATE settings SET value = json_set(value, '$.last_look', ?) WHERE key = 'settings'", (looked,))
        stamp = int(now.timestamp() * 1000)
        for word in BOOKMARKS:
            db.execute("INSERT OR REPLACE INTO bookmarks (language, word, marked, changed_at) VALUES ('en', ?, 1, ?)", (word, stamp))
    db.close()
    print(f"{folder}: ready. To look at it:")
    print(f'  SCHOOL_OF_VOICE_HOME="{folder}" SCHOOL_OF_VOICE_ENGINES="{args.engines}" make run')


if __name__ == "__main__":
    sys.exit(main())
