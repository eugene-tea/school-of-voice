#!/usr/bin/env python3
"""Scores the same recordings with two versions of the first scoring engine, before a newer
one is pinned (docs/DEVELOPMENT.md, "Updating an engine").

What a number means is measured for a version of an engine: what a fluent voice gets, from
where a practice try is clean (`Scoring::native_level` for what is said aloud, `scale::GOOD`), and how
many right words come out weak. This says how those move between two versions, on single
words in each language the app offers, on English sentences, and on words said wrong on
purpose. The recordings are made here by the Mac's voices, of made-up words and sentences:
nobody's own speech is read.

Both versions are run through the app's own script (`scoring/sidecar.py`), each in an
environment and a home folder of its own under `target/engine-compare`. What a version
writes outside its models folder shows up in that home folder and is listed at the end: a
library that keeps something about the machine is found there.

    scripts/engine-compare.py OLD NEW [--languages en,de]

It needs uv, and downloads each version and its model (the one run of the engine that may
use the network). Nothing is read from or written to the app's data folder.
"""
import argparse
import json
import os
import statistics
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SIDECAR = os.path.join(ROOT, "scoring", "sidecar.py")
WORK = os.path.join(ROOT, "target", "engine-compare")
PACKAGE = "pronunciada"
# A word is weak below this: `report::ACCEPT`.
ACCEPT = 0.5

VOICES = {"en": "Samantha", "es": "Mónica", "fr": "Thomas", "de": "Anna", "it": "Alice", "pt": "Luciana", "ru": "Milena"}

WORDS = {
    "en": "think directory weather beautiful today because people through thought really something different important "
          "together already question usually probably actually example problem remember understand between another "
          "morning evening water little people's number always never before after school voice practice sentence "
          "language window record meeting report history bookmark settings summary kitchen rough three those these "
          "world girl comfortable vegetable schedule",
    "es": "pensar directorio tiempo hermoso hoy porque gente pregunta realmente algo diferente importante juntos ya "
          "normalmente probablemente ejemplo problema recordar entender entre otro mañana tarde agua pequeño número "
          "siempre nunca antes después escuela voz práctica frase idioma ventana reunión informe historia cocina "
          "tres mundo",
    "fr": "penser répertoire temps magnifique aujourd'hui parce gens question vraiment quelque différent important "
          "ensemble déjà souvent probablement exemple problème souvenir comprendre entre autre matin soir eau petit "
          "nombre toujours jamais avant après école voix pratique phrase langue fenêtre réunion rapport histoire "
          "cuisine trois monde",
    "de": "denken Verzeichnis Wetter schön heute weil Leute Frage wirklich etwas anders wichtig zusammen schon "
          "gewöhnlich wahrscheinlich Beispiel Problem erinnern verstehen zwischen andere Morgen Abend Wasser klein "
          "Nummer immer niemals vorher nachher Schule Stimme Übung Satz Sprache Fenster Besprechung Bericht "
          "Geschichte Küche drei Welt",
    "it": "pensare cartella tempo bellissimo oggi perché gente domanda davvero qualcosa diverso importante insieme "
          "già solitamente probabilmente esempio problema ricordare capire tra altro mattina sera acqua piccolo "
          "numero sempre mai prima dopo scuola voce pratica frase lingua finestra riunione rapporto storia cucina "
          "tre mondo",
    "pt": "pensar diretório tempo bonito hoje porque gente pergunta realmente algo diferente importante juntos já "
          "normalmente provavelmente exemplo problema lembrar entender entre outro manhã tarde água pequeno número "
          "sempre nunca antes depois escola voz prática frase língua janela reunião relatório história cozinha "
          "três mundo",
    "ru": "думать каталог погода красивый сегодня потому люди вопрос действительно что-то другой важный вместе уже "
          "обычно вероятно пример проблема помнить понимать между другой утро вечер вода маленький номер всегда "
          "никогда раньше после школа голос практика предложение язык окно встреча отчёт история кухня три мир",
}

SENTENCES = [
    "I think the weather is beautiful today",
    "Could you send me the report before the meeting starts",
    "We should probably talk about this problem tomorrow morning",
    "The directory holds three different versions of the same file",
    "She usually remembers people's names without any trouble",
    "It was a rough week but everything worked out in the end",
    "Please open the window in the kitchen",
    "Nobody understood the question the first time it was asked",
    "These vegetables are fresh and those are not",
    "I would rather practice a little every day than a lot once a week",
    "The schedule changed again so the meeting is on Thursday",
    "There is something comfortable about an old chair",
]

# What the voice is told to say, and what it is scored against. A voice of the Mac does not
# make a learner's mistake when it is spelled one: these show a large change, not a small one.
PLANTED = [
    ("sink", "think"), ("tirectory", "directory"), ("directly", "directory"), ("dilectoly", "directory"),
    ("tree", "three"), ("dose", "those"), ("wedder", "weather"), ("vater", "water"), ("lice", "rice"),
    ("ship", "sheep"), ("bet", "bat"), ("zis", "this"), ("wery", "very"), ("sought", "thought"),
    ("I sink the wedder is beautiful today", "I think the weather is beautiful today"),
    ("Please open the vindow in the kitchen", "Please open the window in the kitchen"),
    ("Dose vegetables are fresh", "Those vegetables are fresh"),
    ("We should talk about dis problem tomorrow", "We should talk about this problem tomorrow"),
]


def recording(language, said, kind):
    folder = os.path.join(WORK, "wav", language, kind)
    os.makedirs(folder, exist_ok=True)
    path = os.path.join(folder, "".join(c if c.isalnum() else "_" for c in said)[:80] + ".wav")
    if not os.path.exists(path):
        subprocess.run(["say", "-v", VOICES[language], "-o", path, "--data-format=LEI16@16000", said], check=True)
    return path


def recordings(languages):
    out = []
    for language in languages:
        for word in WORDS[language].split():
            out.append({"kind": "word", "language": language, "said": word, "text": word})
    if "en" in languages:
        out += [{"kind": "sentence", "language": "en", "said": text, "text": text} for text in SENTENCES]
        out += [{"kind": "planted", "language": "en", "said": said, "text": text} for said, text in PLANTED]
    for item in out:
        item["wav"] = recording(item["language"], item["said"], item["kind"])
    return out


def environment(version):
    """A Python environment with one version of the engine, made once."""
    venv = os.path.join(WORK, f"venv-{version}")
    python = os.path.join(venv, "bin", "python")
    if not os.path.exists(python):
        wanted = open(os.path.join(ROOT, "scoring", ".python-version")).read().strip()
        subprocess.run(["uv", "venv", "-q", "--python", wanted, venv], check=True)
        subprocess.run(["uv", "pip", "install", "-q", "--python", python, f"{PACKAGE}=={version}"], check=True)
    return python


def scored(version, work):
    """What the app's script answers for each recording, with this version of the engine."""
    home = os.path.join(WORK, f"home-{version}")
    models = os.path.join(WORK, f"models-{version}")
    os.makedirs(home, exist_ok=True)
    os.makedirs(models, exist_ok=True)
    env = dict(os.environ, SOV_MODELS=models, SOV_ALLOW_NETWORK="1", HOME=home)
    script = subprocess.Popen(
        [environment(version), "-I", SIDECAR], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, env=env
    )
    answers = []
    for item in work:
        script.stdin.write(json.dumps({"op": "score", "wav": item["wav"], "text": item["text"], "language": item["language"]}) + "\n")
        script.stdin.flush()
        answers.append(json.loads(script.stdout.readline()))
    script.stdin.close()
    script.wait()
    left = [os.path.relpath(os.path.join(folder, name), home) for folder, _dirs, names in os.walk(home) for name in names]
    return answers, left


def weak(word):
    return word["prob"] < ACCEPT or any(phone.get("distinct") is not None and phone["distinct"] < ACCEPT for phone in word.get("phones", []))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("old")
    parser.add_argument("new")
    parser.add_argument("--languages", default=",".join(WORDS), help="comma-separated codes; all seven by default")
    args = parser.parse_args()
    languages = args.languages.split(",")
    unknown = [language for language in languages if language not in WORDS]
    if unknown:
        sys.exit(f"no words for {', '.join(unknown)}: the languages are {', '.join(WORDS)}")
    versions = [args.old, args.new]

    work = recordings(languages)
    out, left = {}, {}
    for version in versions:
        out[version], left[version] = scored(version, work)
    print(f"{len(work)} recordings, {PACKAGE} {args.old} against {args.new}\n")

    print("Single words by a voice of the language: the middle rating, where the lowest tenth begins, and the words called weak")
    for language in languages:
        for version in versions:
            rows = [(item, answer) for item, answer in zip(work, out[version]) if item["kind"] == "word" and item["language"] == language]
            ratings = sorted(answer["rating"] for _, answer in rows if answer.get("ok") and answer.get("rating") is not None)
            if not ratings:
                print(f"  {language} {version}: nothing was scored ({rows[0][1].get('error', 'no rating')})")
                continue
            called = [item["said"] for item, answer in rows if answer.get("ok") and any(weak(word) for word in answer["words"])]
            failed = [item["said"] for item, answer in rows if not answer.get("ok")]
            print(
                f"  {language} {version}: {len(ratings)} words, middle {statistics.median(ratings):.3f}, tenth {ratings[len(ratings) // 10]:.3f}, "
                f"lowest {ratings[0]:.3f}, weak {len(called)} {called}" + (f", not scored {failed}" if failed else "")
            )

    if "en" in languages:
        print("\nEnglish sentences: the rating of each, and the words called weak")
        for version in versions:
            answers = [answer for item, answer in zip(work, out[version]) if item["kind"] == "sentence" and answer.get("ok")]
            called = [word["text"] for answer in answers for word in answer["words"] if weak(word)]
            print(f"  {version}: {' '.join(format(answer['rating'], '.2f') for answer in answers)} | weak {called}")

        print("\nWords said wrong on purpose (what was said -> what it is scored as): the rating, and the words called weak")
        for index, item in enumerate(work):
            if item["kind"] != "planted":
                continue
            line = f"  {item['said'][:38]:38} -> {item['text'][:24]:24}"
            for version in versions:
                answer = out[version][index]
                if answer.get("ok"):
                    line += f" | {version}: {answer['rating']:.2f} {[word['text'] for word in answer['words'] if weak(word)]}"
                else:
                    line += f" | {version}: {answer.get('error', '')[:40]}"
            print(line)

    print("\nWritten outside the models folder (into a home folder of its own)")
    for version in versions:
        print(f"  {version}: {left[version] if left[version] else 'nothing'}")
    with open(os.path.join(WORK, f"{args.old}-{args.new}.json"), "w", encoding="utf-8") as file:
        json.dump({"work": work, "out": out}, file, ensure_ascii=False)


if __name__ == "__main__":
    main()
