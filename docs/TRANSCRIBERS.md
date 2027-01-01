# Transcribers compared

The speech-to-text models the app could use, as they stood on 2026-12-29. The app uses
Whisper (large-v3-turbo). This page is for reference; how the transcriber is run is in
[ARCHITECTURE.md](ARCHITECTURE.md), "The engines".

**In short:** Parakeet v3 is as accurate as Whisper once unsure words are left out, and much
faster. TinyASR is tiny and faster still, but leaves about twice as many wrong words, and
does not say which ones it is unsure of.

## What the app needs from one

- **Few wrong words among those it writes.** A word heard wrong is scored against sounds
  nobody said, and comes back as a mispronunciation that never happened. A word left out
  costs less: it is not scored.
- **How sure it is of each word.** The app leaves out a word the transcriber is less than
  0.6 sure of (`MIN_HEARD` in `crates/core/src/report.rs`), and a segment that looks like a
  guess (`nightly.rs`).
- **When each word was said,** to cut the recording into sentences for the scorer.
- **Which language it heard,** so that a recording in another language is left out.
- English, Spanish, French, German, Italian, Portuguese and Russian, on the Mac itself.

Speed matters less: the transcriber runs at night or for **Score Now**, and in Practice only
for what is said freely, not for a text that is read or a try. It counts for a day of
meetings, which may not fit in one night.

## Measured here

The same 326 recordings by each, 43 minutes of English whose words are known, on an M5 Pro.

| | Whisper large-v3-turbo | Parakeet TDT 0.6B v3 | Parakeet TDT 0.6B v2 | TinyASR (en-ru-uk) |
|---|---|---|---|---|
| Wrong words per 100 kept, after the check of certainty | 2.9 | 3.0 | 2.9 | 6.2 (no check) |
| Wrong words per 100 written, before it | 3.8 | 4.7 | 4.4 | 6.2 |
| Words left out, per 100 said | 4.2 | 1.2 | 1.1 | 4.8 |
| All errors, per 100 said | 7.9 | 5.9 | 5.5 | 10.7 |
| Times faster than speech | 2.2, processor | 63, graphics | 69, graphics | 112, processor |
| Memory | not measured | 3.2 GB | not measured | 0.6 GB |
| On the disk | 1.5 GB | 2.5 GB | 2.5 GB | 45 MB |
| Certainty of each word | yes | yes | yes | no |
| Says which language it heard | yes | no | English only | by a second small model |
| Took English for another language | 3 of 326 | – | – | 18 of 326 |
| Languages | 100 | 25, the app's seven among them | English | 75, a model for each few |
| License | MIT | CC BY 4.0 | CC BY 4.0 | Apache 2.0 |

Wrong words per 100 kept, after the check, by kind of speech:

| | Whisper | Parakeet v3 | Parakeet v2 | TinyASR |
|---|---|---|---|---|
| Meetings, natives (40 people) | 3.8 | 3.4 | 3.4 | 5.5 |
| Meetings, learners (14) | 3.7 | 4.1 | 4.2 | 5.9 |
| Reading, natives (12) | 0.8 | 0.7 | 0.8 | 2.5 |
| Reading, Russian accent (26) | 2.1 | 2.9 | 2.7 | 8.3 |
| Reading, learners (36) | 3.6 | 3.2 | 2.9 | 7.6 |

How to read it:

- **Whisper and Parakeet v3 are level.** The difference after the check is 0.1 of a word in
  100 (95% range −0.3 to +0.6). Differences of half a word in the second table are within
  chance.
- **Parakeet's certainty is on a scale of its own.** At Whisper's 0.6 it lets everything
  through. Its limit here was 0.90 (v2: 0.88), set on these same recordings to keep as many
  words as Whisper does, 95 of 100.
- **The speeds compare different parts of the Mac.** Whisper ran as the app runs it, on the
  processor. By the table below it is about 40 times faster than speech on the graphics
  chip.
- **Parakeet's memory** is with the cache of MLX held to 256 MB. Left to itself, it peaked
  at 29 GB.
- A part of what Whisper leaves out in meetings is likely words said twice and false starts,
  which it tidies away.

How it was done: meetings are from AMI (what was said into a headset, six words or more),
the readings from the Speech Accent Archive (one text for everybody) and Common Voice.
Capitals, punctuation, "um" and the way numbers are written do not count as errors. Whisper
ran through `scoring/sidecar.py`; Parakeet through parakeet-mlx 0.8.2 with the models of
mlx-community; TinyASR through its own library (commit c2e03f2, beam 4).

## Published figures for others

From [TinyASR's benchmark](https://github.com/dkaraush/tinyasr/blob/c2e03f2/benchmark.html),
by its authors and not checked here: errors per 100 words in English, the size of the
download, and the speed on an M5 Pro. None of the models that are only in this table has
been tried with the app.

| | Read sentences (FLEURS) | Volunteers (Common Voice 17) | Meetings (AMI) | Audiobooks (LibriSpeech, other) | Download | Times faster than speech | Languages |
|---|---|---|---|---|---|---|---|
| Cohere Transcribe 2 | 3.3 | 4.6 | 12.3 | 2.6 | 4.0 GB | 72 | 14 |
| Cohere Transcribe 2 Nano | 4.4 | 6.6 | 14.7 | 3.2 | 900 MB | 174 | 14 |
| GigaAM Multi v2 | 5.0 | 7.0 | 14.2 | 3.7 | 1.5 GB | 31 | 21 |
| Qwen3-ASR 1.7B | 3.4 | 6.1 | 17.6 | 3.3 | 3.5 GB | 19 | 30 |
| Parakeet TDT 0.6B v3 | 4.9 | 6.7 | 18.3 | 3.5 | 1.2 GB | 67 | 25 |
| Apple Speech | 7.4 | 11.7 | 20.6 | 4.0 | 182 MB | 66 | 24 |
| **Whisper large-v3-turbo** | 4.7 | 10.4 | 23.3 | 3.6 | 1.6 GB | 40 | 100 |
| Moonshine | 12.0 | 19.1 | 26.9 | 7.5 | 120 MB | 127 | 10 |
| TinyASR | 7.8 | 13.5 | 27.7 | 8.3 | 34 MB | 120 | 75 |
| Whisper small | 6.7 | 14.9 | 35.8 | 7.0 | 488 MB | 66 | 100 |
| Whisper large-v3 | 4.1 | 8.5 | 38.5 | 3.3 | 3.1 GB | 19 | 100 |

These count every error alike, words left out among them, so they are not the first line of
the table above. In that line Whisper does better than its place here: much of what it gets
"wrong" in meetings is left out, not misheard. The often-quoted chart that puts TinyASR
level with models a hundred times its size is an average over all its languages; in English
it is not level with them.
