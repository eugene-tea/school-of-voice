#!/usr/bin/env python3
"""Fits a scoring engine to the app's scale, and writes what holds it there.

100 is a typical native speaker talking as people talk (crates/core/src/scale.rs). Where that
is on an engine's own scale is measured here, on the same people for every engine: speakers of
the AMI Meeting Corpus (CC BY 4.0, https://groups.inf.ed.ac.uk/ami/corpus/), natives of North America
and people with another first language, in the same meetings. They go the way speech goes in
the app: written down by its transcriber, then scored from that text by its own scripts.

    uv run --with pyarrow --with numpy scripts/fit-scale.py FOLDER [--engine NAME]... [--write]

FOLDER holds what is to be downloaded first, about 2.3 GB, and gets a file of what the
transcriber wrote, so that a second engine is scored from the same words:
  ami_public_manual_1.6.2.zip    from https://groups.inf.ed.ac.uk/ami/download/ (who is a native)
  the files of FILES below       from https://huggingface.co/datasets/edinburghcstr/ami, folder ihm

It prints the native level of each engine for Scoring::native_level, and with --write puts a
row for each person into scoring/reference.json, which a test holds the scale to. Those rows are
ratings and no names, words or sound. An engine, or a new version of one, is measured before
it is pinned (docs/DEVELOPMENT.md). The engines are the ones the app installed;
SCHOOL_OF_VOICE_ENGINES names another folder of them.
"""
import argparse, collections, json, math, os, pathlib, re, subprocess, tempfile, threading, zipfile

import numpy as np
import pyarrow.parquet as pq

ROOT = pathlib.Path(__file__).resolve().parent.parent
ENGINES = pathlib.Path(os.environ.get("SCHOOL_OF_VOICE_ENGINES") or pathlib.Path.home() / "Library/Application Support/School of Voice/engines")
FILES = [f"train-{n:05}-of-00042.parquet" for n in (2, 6, 8, 11, 13, 14, 16)] + ["validation-00000-of-00005.parquet"]
SCRIPTS = {"pronunciada": ("", "scoring/sidecar.py"), "openpronounce": ("openpronounce", "scoring/openpronounce/sidecar.py")}
WHISPER = "large-v3-turbo"
EACH, SEED = 9, 23
# As scale.rs has it: the accent takes up to MOST off as the log odds of nativeness fall from FROM by WIDTH.
MOST, FROM, WIDTH, WORDS = 0.15, 1.0, 4.0, 6
# And what it adds to the log odds of the version pinned (native_odds). For a new version: how far its
# log odds are from the last one's, on the same recordings.
SHIFT = 0.6


def people(folder):
    text = zipfile.ZipFile(folder / "ami_public_manual_1.6.2.zip").read("corpusResources/participants.xml").decode("latin1")
    out = {}
    for name, about, inside in re.findall(r'<participant nite:id="(\w+)"([^>]*)>(.*?)</participant>', text, re.S):
        region = re.search(r'region="([^"]*)"', inside)
        native = 'native_language="english"' in about.lower()
        if not native or (region and region[1].lower() in ("usa", "canada")):
            out[name] = "native" if native else "learner"
    return out


def utterances(folder):
    """What each person said in one go, 6 to 40 words: EACH of them a person, drawn once."""
    who, by = people(folder), collections.defaultdict(list)
    for file in sorted(FILES):
        table = pq.ParquetFile(folder / file)
        for group in range(table.num_row_groups):
            rows = table.read_row_group(group, columns=["text", "begin_time", "end_time", "speaker_id", "audio_id"]).to_pylist()
            keep = [i for i, r in enumerate(rows) if r["speaker_id"] in who and 6 <= len(r["text"].split()) <= 40 and 2 <= r["end_time"] - r["begin_time"] <= 15]
            if keep:
                sound = table.read_row_group(group, columns=["audio"]).column("audio")
                for i in keep:
                    by[rows[i]["speaker_id"]].append((rows[i]["audio_id"], sound[i].as_py()["bytes"]))
    rng = np.random.default_rng(SEED)
    return [(s, who[s], *by[s][i]) for s in sorted(by) if len(by[s]) >= 8 for i in rng.permutation(len(by[s]))[:EACH]]


class Engine:
    """One of the app's own scripts, talked to as the app does."""

    def __init__(self, name, threads=6):
        folder, script = SCRIPTS[name]
        root = ENGINES / folder if folder else ENGINES
        env = dict(os.environ, SOV_MODELS=str(root / "models"), SOV_THREADS=str(threads), SOV_ALLOW_NETWORK="0", PYTHONDONTWRITEBYTECODE="1")
        self.process = subprocess.Popen(["nice", str(root / "venv/bin/python"), "-I", str(ROOT / script)], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, env=env, text=True)

    def ask(self, **request):
        self.process.stdin.write(json.dumps(request) + "\n")
        self.process.stdin.flush()
        return json.loads(self.process.stdout.readline())

    def end(self):
        self.process.stdin.close()
        self.process.wait()


def through(name, jobs, one, at_once=3):
    """`one(engine, wav, job)` for every job, by a few processes of the engine at once."""
    out = {}

    def work(part):
        engine = Engine(name)
        with tempfile.TemporaryDirectory() as folder:
            wav = f"{folder}/one.wav"
            for job in part:
                subprocess.run(["ffmpeg", "-nostdin", "-v", "error", "-y", "-i", "-", "-ac", "1", "-ar", "16000", wav], input=job[3], check=True)
                out[job[2]] = one(engine, wav, job)
        engine.end()

    threads = [threading.Thread(target=work, args=(jobs[i::at_once],)) for i in range(at_once)]
    [t.start() for t in threads]
    [t.join() for t in threads]
    return out


def main():
    ask = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ask.add_argument("folder", type=pathlib.Path)
    ask.add_argument("--engine", action="append", choices=sorted(SCRIPTS))
    ask.add_argument("--write", action="store_true")
    args = ask.parse_args()
    jobs, kept = utterances(args.folder), args.folder / f"written-{WHISPER}.json"
    texts = json.loads(kept.read_text()) if kept.exists() else {}
    left = [job for job in jobs if job[2] not in texts]
    if left:
        print(f"writing down {len(left)} utterances, once")

        def write(engine, wav, _):
            return " ".join(s["text"].strip() for s in engine.ask(op="transcribe", wav=wav, model=WHISPER, languages=["en"]).get("segments", []))

        texts.update(through("pronunciada", left, write))
        kept.write_text(json.dumps(texts))
    jobs = [job for job in jobs if len(texts[job[2]].split()) >= WORDS]

    def score(engine, wav, job):
        got = engine.ask(op="score", wav=wav, text=texts[job[2]], language="en", strictness=None)
        fine = got.get("ok") and got.get("rating") is not None and not (got.get("audio") or {}).get("retry_recommended")
        return (len(got["words"]), got["rating"], got.get("nativeness")) if fine else None

    odds = lambda p: math.log(min(max(p, 0.001), 0.999) / (1 - min(max(p, 0.001), 0.999))) + SHIFT
    names = sorted({"pronunciada", *(args.engine or SCRIPTS)}, reverse=True)
    said = {name: through(name, jobs, score) for name in names}
    file = ROOT / "scoring/reference.json"
    reference = json.loads(file.read_text()) if file.exists() else {"people": "speakers of the AMI Meeting Corpus (CC BY 4.0), talking in meetings; scripts/fit-scale.py", "engines": {}}
    for name in names:
        rows = []
        for person, kind in sorted({(job[0], job[1]) for job in jobs}):
            own = [(said[name][job[2]], said["pronunciada"][job[2]]) for job in jobs if job[0] == person]
            own = [(mine, accent) for mine, accent in own if mine and accent]
            if len(own) >= 4:
                weights = [mine[0] for mine, _ in own]
                rows.append([kind, round(float(np.average([m[1] for m, _ in own], weights=weights)), 4), round(float(np.average([odds(a[2]) for _, a in own], weights=weights)), 3)])
        less = {k: np.array([r - MOST * min(max((FROM - n) / WIDTH, 0), 1) for kind, r, n in rows if kind == k]) for k in ("native", "learner")}
        level = float(np.median(less["native"]))
        rng = np.random.default_rng(SEED)
        sure = np.percentile([np.median(rng.choice(less["native"], len(less["native"]))) for _ in range(2000)], [2.5, 97.5])
        on = {k: np.percentile(np.minimum(v / level, 1) * 100, [10, 25, 50, 75, 90]).round().astype(int).tolist() for k, v in less.items()}
        print(f"{name}: native level {level:.3f} ({sure[0]:.3f} to {sure[1]:.3f}); on the scale at 10/25/50/75/90%: natives {on['native']}, learners {on['learner']}")
        reference["engines"][name] = rows
    if args.write:
        file.write_text(json.dumps(reference, separators=(",", ":")).replace('],["', '],\n["').replace('"engines":{', '"engines":{\n').replace(':[["', ':[\n["') + "\n")
        print("written:", file)


if __name__ == "__main__":
    main()
