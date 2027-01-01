# SPDX-License-Identifier: GPL-3.0-or-later
# It imports OpenPronounce (AGPL-3.0-or-later), which is not distributed with School of
# Voice: a person installs it from the package index. Run together with it, the two are a
# combination under the AGPL's terms.
"""School of Voice's Python side for its second scoring engine, OpenPronounce.

The same protocol as the first engine's script (one request per line on standard input, one
answer per line on standard output, both JSON), with the requests a scorer answers:

  {"op": "hello"}
  {"op": "prepare"}                                    downloads what is missing; the only
                                                       request that may use the network
  {"op": "score", "wav": "/path.wav", "text": "what was said", "language": "en"}

The engine is called as its authors publish it and its answer is handed back under the names
the app reads. Nothing here judges pronunciation: a probability the engine gives as "the
raters would reject this" is handed back as one minus it, "the raters would accept this",
and that is all the arithmetic there is.

Two things the engine does by default are not asked for. It compares the recording with a
synthetic reading of the sentence, and its default voice for that is a service on the
network, which would be sent the words that were said: `acoustic=False`. And it transcribes
the recording with a second model, which the app has done already: `transcription=False`.
What is left is its sound recogniser and the models that score what it heard.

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

# The model is in the app's folder and nowhere else, whatever the environment the app was
# started in names: deleting that folder removes all of it.
os.environ["HF_HOME"] = os.path.join(MODELS, "huggingface")
os.environ["OPENPRONOUNCE_CACHE_DIR"] = os.path.join(MODELS, "cache")
for elsewhere in ("HF_HUB_CACHE", "HUGGINGFACE_HUB_CACHE", "HF_XET_CACHE", "TRANSFORMERS_CACHE"):
    os.environ.pop(elsewhere, None)
os.environ["HF_HUB_DISABLE_TELEMETRY"] = "1"
if not ONLINE:
    os.environ["HF_HUB_OFFLINE"] = "1"
    os.environ["TRANSFORMERS_OFFLINE"] = "1"
# On the CPU: the same answer on every Mac, and the nightly run is in no hurry.
os.environ.setdefault("OPENPRONOUNCE_DEVICE", "cpu")

_ready = False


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


def engine():
    """The engine with its sound recogniser loaded, which is what takes the time."""
    global _ready
    import openpronounce

    if not _ready:
        try:
            import numpy
            import torch

            if THREADS:
                torch.set_num_threads(THREADS)
            # A second of silence: enough to have the model read from the disk (or, during
            # the install, downloaded).
            openpronounce.recognize_phones(numpy.zeros(16000, dtype="float32"))
        except Exception as error:
            raise Setup(f"the sound recogniser could not be loaded: {error}") from error
        _ready = True
    return openpronounce


def hello(_request):
    return {"python": sys.version.split()[0], "openpronounce": version("openpronounce"), "online": ONLINE}


def prepare(_request):
    if not ONLINE:
        raise RuntimeError("prepare needs SOV_ALLOW_NETWORK=1")
    engine()
    return {"scorer_bytes": folder_bytes(os.environ["HF_HOME"])}


def score(request):
    wav, text = field(request, "wav"), field(request, "text")
    # English is the language the engine's authors measured, and the only one it reads
    # without a program this app does not install.
    if field(request, "language") != "en":
        raise ValueError("this engine scores English only")
    import soundfile

    openpronounce = engine()
    # Read here and handed over as samples: the app writes 16 kHz mono, which is what the
    # engine works in, so its own decoder (which may start another program) is not needed.
    try:
        samples, rate = soundfile.read(wav, dtype="float32")
    except RuntimeError as error:
        # This recording cannot be read; the next one may be fine.
        raise ValueError(str(error)) from error
    if rate != 16000 or samples.ndim != 1:
        raise ValueError(f"expected 16 kHz mono, got {rate} Hz with shape {samples.shape}")
    result = openpronounce.compare_audio_with_text(samples, text, acoustic=False, transcription=False, prosody=False)
    differences = result["differences"]

    words, warnings = [], []
    for word in differences.get("words", []):
        missing = bool(word.get("missing"))
        if word.get("guessed"):
            warnings.append("oov:" + word["word"])
        phones = []
        for phone in [] if missing else word.get("phones", []):
            out = {
                "ipa": phone["expected"],
                "prob": 1.0 - phone["confidence"],
                "start": phone.get("start") or 0.0,
                "end": phone.get("end") or 0.0,
            }
            # What the recogniser heard in its place; "" when it heard nothing there.
            if phone.get("heard") != phone["expected"]:
                out["heard"] = phone.get("heard") or ""
            phones.append(out)
        words.append(
            {
                "text": word["word"],
                "prob": 1.0 - word["confidence"],
                "start": word.get("start") or 0.0,
                "end": word.get("end") or 0.0,
                "omitted": missing,
                "phones": phones,
            }
        )

    scores = result.get("scores") or {}
    return {
        "engine": "openpronounce " + version("openpronounce"),
        "text": text,
        # The raters' scale for how accurately the whole recording was said, 0 to 1.
        "rating": None if scores.get("accuracy") is None else scores["accuracy"] / 100.0,
        "scores": scores,
        "words": words,
        "warnings": warnings,
        # The engine's own word on whether the recording can be judged, and why not.
        "audio": {"issues": result.get("reasons", []), "retry_recommended": not result.get("reliable", True)},
    }


OPS = {"hello": hello, "prepare": prepare, "score": score}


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
