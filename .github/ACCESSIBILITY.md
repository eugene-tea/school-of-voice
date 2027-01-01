# Accessibility

School of Voice should work for everyone who can use the Mac's own apps. This page says
where it stands and how to report a barrier.

## What works

- **VoiceOver.** Every window reads by its words:
  - The sidebar is two tables whose rows read by their words: the three rows that stay in
    sight, and the list under them that scrolls. A word in the sidebar says how often it
    came out right, whether it was practiced and whether it is bookmarked, a heading says
    what the numbers under it are, and a sentence that a search shows from its middle adds
    the whole of it.
  - A button with words on it is called by them and adds what it does, and one with a symbol
    alone is called by what it does, which it also says under the pointer. The microphone,
    the loudspeaker and the speaking figure of a sentence name the sentence; a microphone
    says Stop while it records, and a loudspeaker or a figure while it sounds.
  - What a try is doing ("Listening", "Scoring…") is text beside it, and its result is
    spoken when it arrives and reads as one sentence, with the engine, the rating and what
    to work on, where the page has a number and a word.
  - Every list of words, on the Summary, the Bookmarks page and a sound's page, is of
    buttons, each of which says its whole row: how often the word came out right and of how
    many times, whether that is up or down and from what, and whether it was practiced. The
    row around the word opens the same page for a click; the light under the pointer, the
    blocks and the mark at the row's end are its picture and are not read.
  - The chart of speech says its stretch, its average and its lowest and highest bar. A
    click on one of its bars opens the stretch inside it, which is a shortcut for the
    pointer: the same is done with the choice of span and the steps beside it. The rating
    over it reads as one sentence with how it stands against the stretch before. A word's
    chart says over how many days the word was said, how many of those times it came out
    right, and on how many days it was practiced.
  - On the Practice page the bar of the three ways to practice is called "How to practice",
    the list of readings "Reading", and the box of a text of one's own "Your text", with
    what it is for. Tab leaves the box for the next control and puts no tab in the text.
    Each sentence of a text is a line of its own, the one to read is called so, and a
    sentence that was read says its rating and names its weak words after itself (the ones a
    listener would not have taken for the word first, as "Very weak"), and its help says
    which sound was off in each ("crossing: r as in red"); one that was passed over says
    "Skipped". A line with weak words has an action for each of them in VoiceOver's Actions
    menu ("Open rough") that opens the word's page as a click on the word does. The rating
    beside the microphone is one sentence with what it is of ("86, this session"), and is
    set again without being spoken while the microphone is open; how the session came out is
    spoken once it is closed, when the microphone would no longer hear it. VoiceOver is not
    told word by word, since it would speak into the reading.
  - In Settings a switch or a pop-up reads the name of its row, then what there is to know
    of it. The menu bar item says in words whether it is waiting, recording, paused or not
    recording.
- **Keyboard.** What the report window does most has a menu command, with a key:

  | | |
  |---|---|
  | ⌘F | Search |
  | ⌘[ and ⌘] | Back and forward |
  | ⌥⌘[ and ⌥⌘] | The Summary's earlier and later stretch |
  | ⌥⌘L | The Summary's latest stretch |
  | ⌘E | Hear It |
  | ⌘R | Record, and Stop |
  | ⌘D | Add or remove the bookmark |
  | ⌘+ and ⌘- | Bigger and smaller text |
  | ⌘0 | The report window |
  | ⌘, | Settings |

  The arrow keys move through the sidebar, from its three fixed rows (Summary, Practice and
  Bookmarks) into the list under them and back. The windows are built of the system's own
  controls, which Full Keyboard Access reaches.
- **Voice Control.** A button is called by the words on it ("Click Record").
- **A newer version** is offered in the system's own alert, as a sheet on the window:
  VoiceOver reads its title and text, Return answers its first button and Escape is
  **Later**. What Settings asks (what you do in an app, whether to clear the history) and
  the choice of an app to add are sheets on its window in the same way, and Escape is
  **Cancel**. An alert with **OK** alone closes on Return and on Escape. What you use an app
  for has no answer on Return: it is yours to choose. **Clear History**, which takes the
  history away, is not answered by Return either: it takes a click, or with Full Keyboard
  Access Tab to it and Space.
- **Light and dark.** Every color is one of the system's, so each window follows the
  appearance of the Mac.
- **Increase Contrast.** The system's grays darken. A chart's numbers are in the color of
  text in any case.
- **Reduce Motion.** The Settings window takes the height of a pane at once. The marks
  beside an open microphone, on the Practice page and in a try, which light with the voice,
  do so without fading. The app has no other animation of its own.
- **Without color.** Nothing is told by color alone. The four states of the menu bar item
  differ by shape. The sound to work on is heavier and underlined. The red, orange and green
  of a rating repeat its number and its bar's height; where there are too few words to grade
  there is their count and no bar; in a word's chart the times it came out right are full
  strips and the others outlines; a practiced day has the outline of a microphone under it,
  in a row that is called Practiced. How a try came out is said in words, and the dot before
  them repeats it. That a word went up or down is said in words. The line under a weak word
  is solid or dotted, so that its red and orange repeat what its shape says. While a text is
  read, what is still to be said is grayer than what was said: a difference of how dark the
  ink is, and the sentence to read has a bar beside it.
- **Text size.** The report's page has its own smaller and bigger text, from 0.8 to 1.6
  times the usual size, changed with **Make Text Bigger** and **Make Text Smaller** in the
  View menu (⌘+ and ⌘-), and keeps what was chosen.

## What doesn't yet

- None of this has been tested by people who rely on VoiceOver, Voice Control or Switch
  Control. The checks so far read what each window hands to VoiceOver
  (`school-of-voice voiceover`); nobody has listened to it. Your report is especially
  welcome.
- The bigger text applies to the page only. The sidebar, Settings and the menus keep their
  size. The app does not follow the text size set in System Settings: macOS gives that to
  its own apps and to no other.
- A word of another language than English is read by VoiceOver in the voice VoiceOver is set
  to, not in the word's language. The speaker on a word's page says it in its language.
- The headings of the sidebar are the system's gray, as in the Finder's sidebar. Without
  Increase Contrast they are fainter than the 4.5 to 1 that WCAG asks of text.
- On a chart of more than twelve bars (a month, a word's 30 days) the numbers are not
  written, and are under the pointer only. VoiceOver's sentences do not give every bar
  either: the average, the lowest and the highest of speech, the sum of a word.
- Some controls have no menu command and are reached with Full Keyboard Access or VoiceOver:
  your own recording of the word, the try played back, the best try, the microphone, the
  loudspeaker and the speaking figure of a sentence, the buttons that lengthen a list, the
  button at the sidebar's foot that scores the recordings that wait, and the choices over
  the chart of speech, on the Bookmarks page and on the Practice page.
- With the sound on speakers, what VoiceOver says during a practice try, or while the
  Practice page's microphone is open, can end up in the recording.
- Practice is spoken. There is no other way to do it.
- In a reading, which words have been said well so far is shown and not said: someone who
  cannot see the page learns how a sentence went when it is over, from its line.

## Report a barrier

Open an [issue](https://github.com/eugene-tea/school-of-voice/issues/new) and say it is
about accessibility: what you use (VoiceOver, Voice Control, Increase Contrast, a larger
text size) and what got in the way.
