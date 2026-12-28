# SPDX-License-Identifier: GPL-3.0-or-later
"""School of Voice's Python side.

The app starts this at night, and while someone practises, and talks to it over its standard
input and output: one request per line, one answer per line, both JSON. It calls the
transcriber (faster-whisper) and the pronunciation engine (Pronunciada) as their authors
publish them and hands back what they return. Nothing here judges pronunciation, and
nothing here decides what a result means: that is the app's side.

Requests:
  {"op": "hello"}
  {"op": "prepare", "whisper_model": "small"}         downloads what is missing; the only
                                                       request that may use the network.
                                                       "whisper_from" names a copy of the model
                                                       found on this machine, to start from
  {"op": "transcribe", "wav": "/path.wav", "model": "small", "languages": ["en"]}
  {"op": "score", "wav": "/path.wav", "text": "what was said", "language": "en"}
  {"op": "follow", "text": "a sentence to be read", "ahead": "what comes next", "language": "en"}
  {"op": "hear", "pcm": "<base64 of 16-bit samples, 16 kHz, one channel>"}
  {"op": "followed"}
  {"op": "sounds", "words": ["think", "method"], "language": "en"}
"score" and "followed" take a "strictness" too, for a speaker who is held to more than being
understood: every word is then also given its probability at that strictness ("strict"), and
the engine's second question is asked of the vowels as it is of the consonants.
A reading is followed while it is said: "follow" names the sentence, with the first words
of what comes after it, and answers with the sentence's words as the engine cuts them;
each "hear" hands over what was said since the last and answers with which words have
been said well so far, the sentence's and then those ahead; and "followed" ends it with
what "score" would say of the sentence. One reading at a time.
"sounds" is a dictionary's question, of words nobody has to say: it answers with the sounds
of each, none for a word the engine has not got and would guess at, and loads no model.
A language is its ISO 639-1 code. The transcriber names the language of any recording, and
writes down the words only of one in "languages".
Every answer has "ok"; when it is false, "error" says why, and "setup" is true when the
reason is a model or a package that is missing, which no later request would get past.

Unless SOV_ALLOW_NETWORK=1 is set, nothing is downloaded: a model that is not on the disk is
an error. The audio never leaves the machine either way.
"""

import json
import os
import sys

# The answers go out on the real standard output; anything a library prints (a progress bar,
# a warning) goes to standard error instead, so it cannot break a line of the protocol.
_answers = os.fdopen(os.dup(1), "w", encoding="utf-8")
os.dup2(2, 1)
sys.stdout = sys.stderr
# The app writes UTF-8, whatever the locale it was started in says.
sys.stdin.reconfigure(encoding="utf-8")

ONLINE = os.environ.get("SOV_ALLOW_NETWORK") == "1"
THREADS = int(os.environ.get("SOV_THREADS", "0")) or None
MODELS = os.environ["SOV_MODELS"]

# The models are in the app's folder and nowhere else, whatever the environment the app was
# started in names: deleting that folder removes all of them.
os.environ["PRONUNCIADA_CACHE"] = os.path.join(MODELS, "pronunciada")
os.environ["HF_HOME"] = os.path.join(MODELS, "huggingface")
for elsewhere in ("HF_HUB_CACHE", "HUGGINGFACE_HUB_CACHE", "HF_XET_CACHE"):
    os.environ.pop(elsewhere, None)
os.environ["HF_HUB_DISABLE_TELEMETRY"] = "1"
# ONNX Runtime, which runs the pronunciation model, reports its use to Microsoft from its
# official builds unless this is set before it loads: the Mac's model and system, and an
# identifier it keeps for the machine.
os.environ["ORT_DISABLE_TELEMETRY"] = "1"
if not ONLINE:
    os.environ["HF_HUB_OFFLINE"] = "1"

WHISPER_DIR = os.path.join(MODELS, "whisper")
SCORER_PRECISION = "q4"

_whisper = {}
_scorers = {}
# The reading being followed, or nothing: the engine's follower of it, the sentence and
# its language, and the sound handed over so far.
_following = None


class Setup(Exception):
    """A model or a package is missing: no request can be answered until it is installed."""

    def __str__(self):
        return self.args[0]


def answer(obj):
    # allow_nan=False: NaN is not JSON, and the app could not read the line. A result with
    # one in it is that recording's error instead.
    _answers.write(json.dumps(obj, ensure_ascii=False, allow_nan=False) + "\n")
    _answers.flush()


def field(request, key):
    """What a request must carry. Without it the request is wrong, not the setup."""
    try:
        return request[key]
    except KeyError:
        raise ValueError(f"the request has no {key!r}") from None


def version(package):
    from importlib.metadata import version as installed

    return installed(package)


def folder_bytes(path):
    total = 0
    for root, _dirs, files in os.walk(path):
        for name in files:
            path = os.path.join(root, name)
            # A model cache links its files under a second name; each is counted once.
            if os.path.islink(path):
                continue
            try:
                total += os.path.getsize(path)
            except OSError:
                pass
    return total


def scorer_cached():
    from pronunciada.acoustic import model_cached

    return model_cached(precision=SCORER_PRECISION)


def whisper_cached(name):
    from faster_whisper import download_model

    try:
        download_model(name, local_files_only=True, cache_dir=WHISPER_DIR)
        return True
    except Exception:
        return False


def whisper(name):
    if name not in _whisper:
        try:
            from faster_whisper import WhisperModel

            # On the CPU at full precision. Measured on an M5 Pro with the large model: 2.4
            # times real time, against 1.4 for 8-bit weights, which also misheard a word
            # that full precision got right. (The library's Metal backend was 5.5 times
            # real time, and calls itself experimental.)
            _whisper[name] = WhisperModel(
                name,
                device="cpu",
                compute_type="float32",
                cpu_threads=THREADS or 0,
                download_root=WHISPER_DIR,
                local_files_only=not ONLINE,
            )
        except Exception as error:
            raise Setup(f"the transcriber's model {name!r} could not be loaded: {error}") from error
    return _whisper[name]


def scorer(language):
    """The engine for one language. One model hears every language; what differs is how a
    text is read into the sounds it should have."""
    if language not in _scorers:
        if not ONLINE and not scorer_cached():
            raise Setup("the pronunciation model is not installed")
        import pronunciada

        try:
            _scorers[language] = pronunciada.Scorer(language, precision=SCORER_PRECISION, threads=THREADS)
        except ValueError as error:
            # A language the engine does not score, or one whose own packages are not in
            # the lock: this request's fault, and no other's.
            raise ValueError(f"the pronunciation engine does not score {language!r}: {error}") from error
        except Exception as error:
            raise Setup(f"the pronunciation engine could not be loaded: {error}") from error
    return _scorers[language]


def drop_other_whisper_models(name):
    """Removes transcriber models other than the one in use: each is hundreds of megabytes."""
    from faster_whisper import download_model
    from huggingface_hub import scan_cache_dir

    kept = os.path.realpath(download_model(name, local_files_only=True, cache_dir=WHISPER_DIR))
    cache = scan_cache_dir(WHISPER_DIR)
    others = [
        revision.commit_hash
        for repo in cache.repos
        if not kept.startswith(os.path.realpath(str(repo.repo_path)) + os.sep)
        for revision in repo.revisions
    ]
    if others:
        cache.delete_revisions(*others).execute()


def drop_other_scorer_models():
    """Removes the pronunciation model of an earlier version of the engine: a later one may
    read a file of another name, and the old one is tens of megabytes nothing opens again."""
    from pronunciada.acoustic import PRECISION_FILES

    kept = PRECISION_FILES[SCORER_PRECISION].removesuffix("onnx")
    for root, _dirs, files in os.walk(os.environ["PRONUNCIADA_CACHE"]):
        for name in files:
            if name.startswith("model.") and not name.startswith(kept):
                try:
                    os.remove(os.path.join(root, name))
                except OSError:
                    pass


def seed_whisper(found):
    """Starts the transcriber's model from a copy another program downloaded.

    The copy goes into the app's folder like any other model, so deleting that folder still
    removes everything, and the other program's copy is left as it is. The library then
    looks the model up at its source and fetches whatever the copy lacks.
    """
    import shutil
    import subprocess

    def clone(source, target, tree=False):
        # A clone where the file system makes them: no second gigabyte on the disk.
        flags = "-Rc" if tree else "-c"
        if subprocess.run(["cp", flags, source, target], capture_output=True).returncode != 0:
            if tree:
                shutil.rmtree(target, ignore_errors=True)
                shutil.copytree(source, target, symlinks=True)
            else:
                shutil.copyfile(source, target)

    target = os.path.join(WHISPER_DIR, os.path.basename(os.path.normpath(found)))
    if os.path.exists(target) or not os.path.isdir(found):
        return
    os.makedirs(WHISPER_DIR, exist_ok=True)
    clone(found, target, tree=True)
    # A cache keeps its large files in a place of its own beside the models and links to
    # them: a link copied as a link points nowhere here, so the file itself is brought over.
    blobs = os.path.join(found, "blobs")
    for name in os.listdir(blobs) if os.path.isdir(blobs) else []:
        source, copied = os.path.join(blobs, name), os.path.join(target, "blobs", name)
        if os.path.islink(source) and os.path.isfile(source):
            if os.path.lexists(copied):
                os.remove(copied)
            clone(os.path.realpath(source), copied)


def hello(_request):
    return {
        "python": sys.version.split()[0],
        "pronunciada": version("pronunciada"),
        "faster_whisper": version("faster-whisper"),
        "scorer_ready": scorer_cached(),
        "online": ONLINE,
    }


def prepare(request):
    if not ONLINE:
        raise RuntimeError("prepare needs SOV_ALLOW_NETWORK=1")
    name = field(request, "whisper_model")
    if request.get("whisper_from") and not whisper_cached(name):
        seed_whisper(request["whisper_from"])
    whisper(name)
    # The model is the same for every language, so the first one fetches it for all.
    scorer("en")
    drop_other_whisper_models(name)
    drop_other_scorer_models()
    return {
        "whisper_model": name,
        "whisper_bytes": folder_bytes(WHISPER_DIR),
        "scorer_bytes": folder_bytes(os.environ["PRONUNCIADA_CACHE"]),
    }


def transcribe(request):
    name, wav = field(request, "model"), field(request, "wav")
    import soundfile

    model = whisper(name)
    # Read here and handed over as samples: the app writes 16 kHz mono, which is what the
    # transcriber works in, so its own decoder is not needed.
    try:
        samples, rate = soundfile.read(wav, dtype="float32")
    except RuntimeError as error:
        # This recording cannot be read; the next one may be fine.
        raise ValueError(str(error)) from error
    if rate != 16000 or samples.ndim != 1:
        raise ValueError(f"expected 16 kHz mono, got {rate} Hz with shape {samples.shape}")
    languages = field(request, "languages")
    segments, info = model.transcribe(
        samples,
        beam_size=5,
        word_timestamps=True,
        condition_on_previous_text=False,
        vad_filter=False,
    )
    out = {
        "model": name,
        "language": info.language,
        "language_probability": info.language_probability,
        "segments": [],
    }
    # Decoding happens while the segments are read. A recording in a language nobody asked
    # for is not decoded at all.
    if info.language not in languages:
        return out
    for segment in segments:
        out["segments"].append(
            {
                "start": segment.start,
                "end": segment.end,
                "text": segment.text,
                "avg_logprob": segment.avg_logprob,
                "no_speech_prob": segment.no_speech_prob,
                "compression_ratio": segment.compression_ratio,
                "words": [
                    {"word": word.word, "start": word.start, "end": word.end, "probability": word.probability}
                    for word in (segment.words or [])
                ],
            }
        )
    return out


def score(request):
    wav, text, language = field(request, "wav"), field(request, "text"), field(request, "language")
    return scored(scorer(language), scorer(language).score(wav, text), request.get("strictness"))


def scored(engine, result, strictness):
    """What the engine made of a recording, as the app reads it."""
    from pronunciada.report import payload
    from pronunciada.text.ipa import is_vowel

    out = payload(result, debug=False)
    out.pop("timing_ms", None)
    # The engine's second question, for each consonant that was said: the probability that it
    # came out as itself and not as the sound nearest to it. Its main score lets a near
    # twin pass ("sink" for "think"); this does not. Which sound the twin was is left out.
    # Of a vowel it is asked only where the app says how strict to be.
    strict = None if strictness is None else engine.rescore(result, strictness)
    for wi, word in enumerate(out["words"]):
        if word.get("omitted"):
            continue
        if strict is not None:
            word["strict"] = strict.words[wi].prob
        for pi, phone in enumerate(word["phones"]):
            if strict is not None or not is_vowel(phone["ipa"]):
                phone["distinct"] = result.contrast(wi, pi)["prob"]
    out["engine"] = "pronunciada " + version("pronunciada")
    # The engine's grade of the whole recording, on the raters' scale. Its probabilities are
    # verdicts (would a listener accept this?) and sit near 1 for any word that passes; its
    # authors say to decide with those and to show this.
    out["rating"] = (out.get("scores") or {}).get("accuracy")
    return out


def follow(request):
    """Begins to follow one reading of a text. The engine calls this part experimental: it
    marks a word once it has been said well, and says nothing of a word until the end."""
    global _following
    text, language = field(request, "text"), field(request, "language")
    _following = None
    engine = scorer(language)
    own = [word.text for word in engine.live(text, sample_rate=16000).result.words]
    # With the words that come next in the text: a reader who has gone on to them has
    # finished the sentence, and its last word is judged as one with a word after it.
    ahead = (request.get("ahead") or "").strip()
    _following = (engine.live(f"{text} {ahead}" if ahead else text, sample_rate=16000), text, language, [])
    return {"words": own}


def hear(request):
    import base64

    import numpy

    if _following is None:
        raise ValueError("no reading is being followed")
    samples = numpy.frombuffer(base64.b64decode(field(request, "pcm")), dtype="<i2")
    _following[3].append(samples)
    state = _following[0].feed(samples)
    return {"said": [word.correct for word in state.words], "seconds": state.duration}


def followed(request):
    global _following
    if _following is None:
        raise ValueError("no reading is being followed")
    import numpy

    (_, text, language, heard), _following = _following, None
    samples = numpy.concatenate(heard) if heard else numpy.zeros(0, dtype="<i2")
    if len(samples) < 1600:
        raise ValueError("nothing was heard of the reading")
    # The sentence alone is scored, as any recording of it would be: the words ahead were
    # there to be followed, and scored with it they would count as words left out.
    from pronunciada.audio import load_audio

    engine = scorer(language)
    result = engine.score(load_audio((samples.astype(numpy.float32) / 32768.0, 16000)), text)
    return scored(engine, result, request.get("strictness"))


def sounds(request):
    """How each word is made of sounds, by itself, as the engine expects to hear it."""
    from pronunciada.core import phones_for

    words, language = field(request, "words"), field(request, "language")
    return {"sounds": [spelled(phones_for, word, language) for word in words]}


def spelled(phones_for, word, language):
    try:
        read = phones_for(word, language)["words"]
    except ValueError:
        return []
    if any(part["oov"] for part in read):
        return []
    return [phone["ipa"] for part in read for syllable in part["syllables"] for phone in syllable["phones"]]


OPS = {"hello": hello, "prepare": prepare, "transcribe": transcribe, "score": score, "follow": follow, "hear": hear, "followed": followed, "sounds": sounds}


def main():
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        try:
            request = json.loads(line)
            op = request.get("op") if isinstance(request, dict) else None
            if not isinstance(op, str) or op not in OPS:
                raise ValueError("not a request this script answers")
            answer({"ok": True, **OPS[op](request)})
        except (Setup, ImportError) as error:
            # A missing model, or packages that do not fit together: every request would fail
            # the same way.
            answer({"ok": False, "setup": True, "error": f"{type(error).__name__}: {error}"})
        except Exception as error:
            # This request, this recording or this text: the engines raise ValueError for one
            # they cannot read, and a library may raise anything at all over one it did not
            # expect. The next request may be fine.
            answer({"ok": False, "error": f"{type(error).__name__}: {error}"})


if __name__ == "__main__":
    main()
