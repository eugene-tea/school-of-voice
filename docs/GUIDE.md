# The guide

A short page for looking things up. What the app does is in the [README](../README.md).

## Setting up

1. Download
   [School-of-Voice.dmg](https://github.com/eugene-tea/school-of-voice/releases/latest/download/School-of-Voice.dmg),
   open it and drag the app into Applications. You need a Mac with Apple silicon and macOS
   14.2 or later.
2. Open the app and go down the list it shows: the language, the microphone, the engines,
   meetings, and opening at login.
3. Press **Install** for the engines. It is a download of about 1.9 GB, and less if the Mac
   already has the same Whisper model.
4. Press **Try Practice Now** to get a first score right away. The first full report comes
   in the morning.

When a new version is out, the app offers it as you open the window. **Install and
Relaunch** does the whole update, with the newer engine when there is one.

## The menu bar icon

| | |
|---|---|
| Three bars | Waiting for you to dictate |
| A dot | Recording you |
| Two bars | You paused it |
| A slash | Recording is off while a call is on, or while a meeting plays on speakers |

**Pause** in its menu gives you an hour, the rest of the day, or as long as you like.

## Overnight scoring

The app scores the day at 2 AM, and Settings can choose another hour. If the Mac is asleep
then, scoring starts when it wakes. If it was off, the recordings wait for the next night,
and **Score Now** at the foot of the sidebar scores them right away.

## Reading the report

- **Words to work on** are the words that came out weak more often than usual, over the last
  seven days. The number beside a word is how often it came out right.
- **Sounds** are the ones that came out weak often, across all words.
- **The underline** shows how far off a word was. Solid red means a listener could have
  heard another word. Dotted orange means the word came across, with an accent. Rest the
  pointer on it to see which sound it was.
- **Times You Said It** has a strip for each time you said the word: green when it came out
  right, a red outline when it was off. A small microphone marks the days you practiced it.
- **A day, or an hour, needs fifty words** to get a score. Until then you see its word
  count.

## What a score means

**100 is a typical native speaker** doing the same as you, talking or reading. Green starts
at 95 and orange at 78.

The score looks at how accurately you said the words, and at how much you sound like a
native speaker. An accent takes up to 15 points.

We set the scale with recordings of 25 Americans and Canadians talking in meetings, and nine
of ten scored 95 or more. People with another first language, in the same meetings, were
mostly between 84 and 95. For the other languages we used the Mac's own voices, so those
scores are less certain.

Reading aloud and trying a word are judged strictly, down to the vowels and small words like
"the". Everyday talk is judged more gently, because native speakers blur those too. A single
word gets **Right**, **Almost** or **Not yet**, since it takes about six words to hear an
accent.

## Practice

- **Speak Freely:** talk, or read from a book. Each part is written down and scored after
  you pause.
- **Readings:** short sentences for a single sound, classics like tongue twisters, everyday
  talk, and denser texts. **Bookmarked Words** makes a reading from sentences you said
  yourself, and so does **Practice These Sentences** on a word page.
- **Your Text:** paste anything you like. **Get a Text from an AI Assistant** writes a
  request with the words to work on, ready to copy into any assistant.

Five marks beside the microphone show how well it hears you, and three or four is a good
level. The microphone closes when you press it again, leave the page, get a call, or stay
quiet for five minutes.

Practice keeps its own scores and its own list, and the report shows everyday speech.

## What is recorded

**When.** The app records while another app is using the microphone, and while you practice.

**In which apps.** It knows most code editors, terminals, AI assistants and dictation tools.
When it meets a new app, it records you there while you wear headphones, and lists the app
under **New Apps** in Settings. You can then choose dictation, meetings, or never.

**In meetings.** Your own microphone is recorded in the browser, Zoom, Teams, Webex and
Slack, while the meeting plays on headphones. Bluetooth counts as headphones. If you use a
USB headset or a cable, choose **Headphones** in Settings, under Recording, where you can
also turn meetings off.

**In private calls.** FaceTime, the phone, WhatsApp, Signal, Telegram and other messengers
are always left out.

**For how long.** Recordings and everything you said in them are deleted after seven days.
You can choose from one day to three weeks.

**What stays.** The statistics: when you spoke, for how long, and how it was rated. For
words that gave you trouble, that you practiced or bookmarked, also how often you said them
and how often they came out right. You can clear it all in Settings, under Storage.

**Where.** In `~/Library/Application Support/School of Voice`, on the Mac. The folder is
left out of Time Machine and other backups.

**Online.** The app downloads its engines when you install them, and asks GitHub for a new
version once a day at most. That request says nothing about you, and you can turn it off.

## More than one Mac

Turn on **Keep a copy in iCloud Drive** in Settings, under Storage, on each Mac. Statistics
and bookmarks are then added up, so a day at the office and an evening at home are one day.
A new Mac gets everything from the first day. Recordings and sentences stay on the Mac that
made them.

## The engines

Whisper writes down what you said, and
[Pronunciada](https://pronunciada.dev/) scores it. Both live in the `engines`
folder next to the recordings, and deleting that folder removes them.

For English you can also try
[OpenPronounce](https://github.com/OpenPronounce/OpenPronounce), which names the sound it
heard. Quit the app and run

```sh
"/Applications/School of Voice.app/Contents/MacOS/school-of-voice" engines use openpronounce
```

Then open the app again. Settings now let you choose the engine and install it, a download
of 2.3 GB. Reading a text aloud in Practice needs Pronunciada.

## Keyboard and accessibility

⌘F searches, ⌘R records and stops, ⌘E plays the word, ⌘D bookmarks it, and ⌘+ and ⌘- change
the text size. [Accessibility](../.github/ACCESSIBILITY.md) has the full list, and how the
app works with VoiceOver.

## Licenses

School of Voice is free software under the [GNU General Public License](../LICENSE), version
3 or later. You can use it, change it and share it, and when you share it you pass on the
source under the same license. The name and the icon belong to this app, so please give a
changed version its own. Versions up to 0.4.0 came under the MIT license.

The Rust packages it is built from are under permissive licenses, listed in **About School
of Voice** under **Acknowledgements**.

The engines are separate downloads from their own authors, under these licenses:

- **faster-whisper** and **CTranslate2** (MIT), with OpenAI's Whisper model `large-v3-turbo`
  (MIT).
- **Pronunciada** (Apache-2.0), with the speech model
  [Ciada](https://github.com/moglearn/ciada) (Apache-2.0) and an addition made from ZIPA by
  Zhu et al. (CC BY 4.0). Its dictionaries are CMUdict (BSD-style), ipa-dict (MIT), and data
  derived from Wiktionary (CC BY-SA 4.0).
- **OpenPronounce** (AGPL-3.0 or later), if you install it.
- **uv** (Apache-2.0 or MIT), which installs them, and Python packages under licenses of
  their own, each named in `scoring/uv.lock`. Most are permissive. PyAV and soundfile bring
  FFmpeg (GPL) and libsndfile (LGPL), soxr is LGPL, and certifi and tqdm are MPL-2.0.

Mac, macOS and iCloud are trademarks of Apple Inc. School of Voice is an independent
project.
