#!/usr/bin/env python3
"""Makes a data folder of made-up speech, for screenshots and demonstrations: nobody's own
words are in a picture of it.

The speech is said by one of the Mac's English voices, with a learner's usual slips written
into some words ("sink" for "think", "wersion" for "version"), fewer of them from week to
week. It goes through the app's own run: each recording is put into the folder as a clip
(`school-of-voice import`) and the real engines transcribe and score it
(`school-of-voice nightly`), so the windows show what the engines made of it and nothing
is drawn by hand. A few words then get days of practice and a bookmark, and some clips of
today are left waiting to be scored.

    scripts/demo-data.py FOLDER [--days 21] [--voice Daniel] [--waiting 3]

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
BOOKMARKS = ["think", "anything", "variable", "through"]
# Where the speech was said: an editor, a terminal, an assistant.
APPS = ["com.microsoft.VSCode"] * 5 + ["com.apple.Terminal"] * 2 + ["com.anthropic.claudefordesktop"] * 3


def say(sentence, day_share, days_ago, chance):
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
        out += [before, said if chance.random() < often else meant]
    return "".join(out + [rest])


def run(binary, env, *args, quiet=False):
    done = subprocess.run([str(binary), *args], env=env, text=True, capture_output=quiet)
    if done.returncode != 0:
        raise SystemExit(f"error: school-of-voice {' '.join(args[:1])} failed" + (f"\n{done.stderr}" if quiet else ""))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("folder", type=pathlib.Path)
    parser.add_argument("--days", type=int, default=21, help="how many days of speech, today the last (21 at most)")
    parser.add_argument("--voice", default="Daniel", help="the English voice that speaks (see `say -v '?'`)")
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

    def record(text, when, app, wav):
        subprocess.run(["say", "-v", args.voice, "-o", str(wav), "--data-format=LEI16@16000", text], check=True)
        # The folder keeps its recordings as long as the app lets anyone: the days are the demonstration.
        run(args.binary, env, "import", str(wav), when.strftime("%Y-%m-%dT%H:%M"), app, "21", quiet=True)

    with tempfile.TemporaryDirectory() as scratch:
        wav = pathlib.Path(scratch) / "said.wav"
        clips = 0
        for ago in range(days - 1, -1, -1):
            day = today - datetime.timedelta(days=ago)
            share = 1.0 if days == 1 else 1.0 - ago / (days - 1)
            # More is said in the week the list is made of; a weekend day has less.
            count = (8 if ago < 7 else 4) - (2 if day.weekday() >= 5 else 0)
            minutes = sorted(chance.sample(range(9 * 60, 17 * 60 + 30), count))
            for minute in minutes:
                when = datetime.datetime.combine(day, datetime.time(minute // 60, minute % 60))
                if when > now:
                    continue
                said = " ".join(say(sentence, share, ago, chance) for sentence in chance.sample(SENTENCES, chance.choice([2, 3, 3])))
                record(said, when, chance.choice(APPS), wav)
                clips += 1
        print(f"{clips} clips said by {args.voice} over {days} days; scoring them", flush=True)
        run(args.binary, env, "nightly")

        for index in range(args.waiting):
            when = now - datetime.timedelta(minutes=5 + 11 * (args.waiting - index))
            if when.date() == today:
                record(" ".join(say(sentence, 1.0, 0, chance) for sentence in chance.sample(SENTENCES, 2)), when, chance.choice(APPS), wav)

    # Practice and bookmarks are a person's own doing, which no run makes: they are written
    # as the app writes them (crates/core/src/history.rs, `record_try`; the bookmarks table).
    db = sqlite3.connect(folder / "coach.db")
    with db:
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
        stamp = int(now.timestamp() * 1000)
        for word in BOOKMARKS:
            db.execute("INSERT OR REPLACE INTO bookmarks (language, word, marked, changed_at) VALUES ('en', ?, 1, ?)", (word, stamp))
    db.close()
    print(f"{folder}: ready. To look at it:")
    print(f'  SCHOOL_OF_VOICE_HOME="{folder}" SCHOOL_OF_VOICE_ENGINES="{args.engines}" make run')


if __name__ == "__main__":
    sys.exit(main())
