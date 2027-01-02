# Changelog

What changed in each release of LinkCtrl for Linux, newest first. Every release on the [Releases page](https://github.com/VoidedKN0X/LinkCtrl-Linux/releases) has the same notes, with the download and its SHA-256.

This file follows the release list in the app's AppStream metadata (`data/com.vknxworks.LinkCtrl.metainfo.xml`), which is what GNOME Software shows.

## v1.0.29 (2027-01-02)

**Fixed:** the touchpad's pointer speed can be typed in full. A number outside 0.25 to 4 turns red and isn't taken, with a line that says what is possible; before, it silently became the nearest one.

**Fixed:** scrolling with a finger that began on a slider or on the pointer speed no longer changes it on the way: the computer's volume, the place in a song, the volume of its player, the speed. The computer hears of it only when your finger moves sideways or is lifted; before, a finger that scrolled past set it for a moment.

**Fixed:** tapping the pointer speed opens the on-screen keyboard, and a typed speed is kept when you close the app right after typing.

**Improved:** With the phone on its side and the keyboard open, a long title takes one line instead of two, and the field you type in stays in sight in a few more cases.

**Under the hood:** the libraries for the connection to the keyring are up to date. A file that is being saved for the first time at the very moment it is read is no longer taken for a damaged one.

## v1.0.28 (2026-12-31)

**Fixed:** **The touchpad speed stays as you set it.** Opening the page for the touchpad speed was enough to set it back to 0.25×, the slowest. If your touchpad became slow for no reason, that was it: set the speed again under Settings, Touchpad speed. A speed can also be typed with a comma now.

- Adding a device by its address waits for a whole address (four numbers, like 10.0.0.5); anything else is marked in red. Before, the window closed and what you had typed was gone.
- Adding a command waits until both the name and the command are filled in. Before, a half filled one was dropped without a word.
- Closing the window to save a file no longer ends the app now and then (a fault in GTK's file window).

Tested on a PC with the phone's system: speeds from 0.25× to 4× set, the page opened and left, the value and the settings file the same as before; every switch turned, the app ended and opened again, all kept; paired with a second LinkCtrl, text and a file sent, the file arrived. On a Fairphone 6: the update from 1.0.27 with a PIN, a wrong and the right PIN, the touchpad speed page, and locking again.

## v1.0.27 (2026-12-31)

**Pairing: the key now stands directly under the title.** At large text it was below the explanation, out of sight, while "Accept" was already in reach. It has been like that since the first version. The key is now in sight as soon as the question opens, also with a long device name and with the phone on its side, and the same goes for pairing that you start on this phone. Always compare the key on both screens before you accept.

**Fixed: the certificate fingerprints were in tiny letters.** Since version 1.0.23, the SHA-256 fingerprints under "Encryption" on a device's page and on the "You" page were shrunk to fit. They now have the same size as the text around them and stand in groups of four, so you can compare them with the other device again.

**Large text:** words on the buttons of a device's page and the Remote page no longer break in the middle ("Volum-e"), and longer labels are no longer cut off with "…". The Devices page and the touchpad no longer reach past the right edge of a narrow screen. After turning the phone on its side and back, the Remote and Settings pages fit again too.

Checked on a PC with the phone's system and made-up devices: the pairing question in English, Dutch, German and French on a screen of 360 points at normal text and at 1.3 and 2 times the size, also with a long name, on its side, and turned while it was open; the Devices page, a device's page, the "You" page, the Remote page and the touchpad. One word is still too long at 2 times: the German "Zwischenablage" breaks with a hyphen on its button. On a Fairphone 6: updated from the last version with an app PIN, a wrong and the right PIN, five starts, pairing with a made-up computer. Not tried: a real second device, a real finger on the screen.

## v1.0.26 (2026-12-31)

"Forgot PIN?" now erases only once your phone's keyring is open. The keyring can ask for its password first, and that question can stay up for two minutes; before, your paired devices and settings were already deleted while it waited (found by reading). Close the question, leave it unanswered or answer the phone's own question with no, and nothing is touched: the page says the lock is still on. Checked on a Fairphone 6 with made-up data and a test build of the same code: updated from 1.0.25 with a PIN, a wrong PIN refused, the right one opens, five locked starts in a row, and "Forgot PIN?" to its end. On a PC with the phone's system: every file compared before and after for each of those answers, and the pages in German and French on a window 360 px wide.

## v1.0.25 (2026-12-30)

**Better with large text:** the words in empty text fields are shown whole, such as "Type on the computer".

**Better in German, French and Dutch:** the last line of the page about you is translated.

Checked on a PC with the phone's system and made-up data: the pages in German and French with large text and long names; the app lock turned on and off with both keyring services; 400 starts one after another, half of them with the app lock on and half on one processor core. On a Fairphone 6: updated from the last version with an app PIN, a wrong and the right PIN, five starts. Not tried: a real finger on the screen.

## v1.0.24 (2026-12-30)

**Fixed:** a PIN typed while the phone asks for the keyring's password now says "Waiting for the keyring", and LinkCtrl opens by itself after the answer. Before, the page could stand still.

**Better with large text:** the names in the tab bar are shown whole.

**Fixed:** a page scrolls too when the finger starts on text that can be marked, such as the pairing key.

Checked on a PC with the phone's system and made-up data: the keyring's password asked and answered late, also with a PIN typed in the meantime; the pages in German with large text and long names; 400 starts one after another, half of them with the app lock on and half on one processor core. On a Fairphone 6: updated from the last version with an app PIN, a wrong and the right PIN, five starts. Not tried: a real finger on the screen.

## v1.0.23 (2026-12-30)

**Better:** On the app lock's page a wrong PIN is now always told in sight, also with the phone on its side and the page scrolled down. During the wait after five wrong tries the page stays where you scrolled it, so "Forgot PIN?" can be reached. "Forgot PIN?" says that your phone's password is asked first, and when it isn't confirmed, that nothing was deleted.

At large text long page titles and headings go on in a second line, and long words in the settings get smaller letters instead of breaking. In German your device is called "Smartphone" everywhere.

Pictures from a paired device (a player's cover, a notification's picture) are looked at first: a damaged JPEG XL picture could keep the system's picture reader busy for ever, so JPEG XL isn't shown any more. What such a notification looks like in the phone's own shell was not looked at.

Tested on a Fairphone 6: updating over 1.0.22 with an app PIN, unlocking by touch and with typed digits. The rest was seen in the same system on a PC, with a made-up paired device. Turning the phone itself and a finger on the screen were not tried.

## v1.0.22 (2026-12-29)

**Fixed: the pages fit the screen in large text, and what you type stays in sight above the keyboard.** In large text the pages could be wider than the screen; titles and long lines now fit. With the phone on its side the touchpad and its keys stand next to each other. When you drag something with the touchpad, it is let go where your finger stopped, not a little before, and the laser pointer stays off after you lift your finger. In questions and on pages with a text field, the field stays in sight when the keyboard leaves little room. The app lock's PIN is kept more carefully: when the phone's storage is full or its keyring doesn't answer, LinkCtrl says so and the lock stays as it was, and your PIN stays when the phone's keyring service, gnome-keyring, is replaced by its successor oo7. A rare case in which the app wouldn't have opened is gone; it was found in another Ctrl app and never seen in LinkCtrl. Tested on a PC with the phone's system: all of this, "Forgot PIN?" and 100 starts in a row. On a Fairphone 6: the update from 1.0.21 with a PIN and a paired made-up computer, lock and unlock, and the touchpad page in large text (that the computer gets the taps and movements was checked on the PC). Not tried: a real computer, a real finger, and turning the phone itself.

## v1.0.21 (2026-12-27)

Going to another tab while LinkCtrl asked for your finger could still turn fingerprint unlock on. The question now ends when you leave the page. (Seen on a Fairphone 6 with a stand-in fingerprint reader; not tried with a real finger.)

## v1.0.20 (2026-12-26)

Changing the PIN: when LinkCtrl locked between your current and your new PIN and was opened with a fingerprint, it went on without asking for the current one, so a new PIN could be set without it. It starts at the current PIN again now.

A screen reader now says the name of the delete key on the PIN page.

Checked on a PC with the phone's system: locked at the new PIN, opened with a stand-in fingerprint reader; the current PIN is asked, a new one is refused, the old one still opens LinkCtrl. Checked on a Fairphone 6 with a test build that stays off the network: the update keeps the PIN; a wrong PIN is refused. Not tried: a real finger.

## v1.0.19 (2026-12-26)

"Browse this device": the phone's list of computers that may log in (~/.ssh/authorized_keys) stays whole now. When that file held a character LinkCtrl couldn't read, it was taken for empty and written anew, and other keys in it were lost. Now every other line stays exactly as it is, and a file that can't be read or saved is left alone. The phone and the computer say so then, and also when LinkCtrl's own line couldn't be taken out again.

Turning on "Unlock with fingerprint" asks for your PIN first now, so that nobody else can add a finger as a way in. When a fingerprint is added to or removed from your phone, fingerprint unlock turns off, and the lock page says so.

The fingerprint reader is given back when you leave LinkCtrl, and the question comes back by itself when you return. A reader that another app is using is tried once more, without a red message.

The page that asks for your PIN in Settings has a back button now. Leaving it while the PIN is being checked turns nothing on or off afterwards, and when the lock comes on during that check, it stays on.

A setting or a settings file that can't be saved is said now. In large text, messages and the buttons in questions show their whole text.

Tried on a Fairphone 6 with a made-up computer and a stand-in fingerprint reader: pairing, sending a file, a notification with its button, a computer's key let in for browsing and taken out again, the lock. Unreadable key files and the lock coming on in the middle of a PIN check were tried on a PC with the phone's system. Not tried: a real finger, and a real computer with KDE Connect.

## v1.0.18 (2026-12-26)

While LinkCtrl is locked, the page for sending files no longer shows over the lock. A file handed over by another app now waits until you unlock; before, the names of your computers could be seen there and the file could be sent without the PIN.

A pairing request from a notification opens the page with the key first, after the unlock. Answers and buttons on a computer's notification only work for a notification and a button that LinkCtrl has shown.

A setting that can't be saved is said, once, and not over the lock.

Turning on "Unlock with fingerprint" asks for your PIN first now, so that nobody else can add a finger as a way in. Read in the code and tried with a stand-in reader; a real finger was not tried.

The page that asks for your PIN in Settings has a back button now. Leaving it while the PIN is being checked turns nothing on or off afterwards, and a wrong PIN still counts. (In 1.0.17 the lock could still go off then, found by reading.)

## v1.0.17 (2026-12-25)

**Fixed:** "find my phone" didn't ring: the phone's service for ringtones and vibration refused the request. Now it's asked the right way, and "Found it" ends it.
**Fixed:** the PIN keys no longer move when the text above them changes or goes.
**New:** a short vibration for PIN keys, switches and another tab, and a firmer one for a wrong PIN. It follows the phone's own feedback setting and makes no sound.
Settings that can't be read are kept aside, and while the phone's keyring is silent the app lock waits for it instead of guessing.
Seen on a Fairphone 6: an update from 1.0.16 with a PIN, damaged settings, damaged lock files with a silent keyring, and the ringing with a stand-in for the ringing service. A real second device asking, and turning the lock off with a silent keyring, weren't tried with this version; nor was the real ringtone.

## v1.0.16 (2026-12-25)

Damaged settings, paired devices and lock files no longer count as empty: they are kept under another name, you are told once, and the app lock stays on. When this phone's identity can't be read, LinkCtrl says so and never replaces it by itself; it only makes a new one when you ask for it. Text you were typing stays when you unlock LinkCtrl. When unpairing a device can't be saved, LinkCtrl says so and the device stays paired; that part, and telling the other device, were only checked with automatic tests.

## v1.0.15 (2026-12-24)

**Fixed:** the app lock now covers everything of LinkCtrl, open dialogs included. After unlocking, what was open and typed is still there.
Fixed: long values, such as when to lock again, are no longer cut off.

## v1.0.14 (2026-12-24)

The app PIN page shows a dot for every digit you type again, and a wrong PIN is shown in red. Turning the app lock on or off no longer jumps back to the top of Settings.

## v1.0.13 (2026-12-24)

After wrong PINs, the wait goes on while LinkCtrl is closed, and a wait that is over no longer starts again when you open LinkCtrl again.

## v1.0.12 (2026-12-24)

When the phone's keyring doesn't answer at the start, LinkCtrl no longer makes a new identity for this phone (paired computers then didn't know it any more). It says that it can't connect yet and goes on by itself when the keyring answers. A PIN that couldn't be checked is no longer called wrong and isn't counted, and the app lock doesn't turn off while the keyring isn't answering.

## v1.0.11 (2026-12-24)

Pairing is more reliable: an answer that comes at once can no longer undo a pairing you just accepted, and a new request right after you declined is no longer lost. While LinkCtrl is locked, its PIN page no longer wakes the phone twice a second.

## v1.0.10 (2026-12-23)

Opening LinkCtrl uses much less battery. The pairing question fits the screen with large text. "Forgot PIN?" forgets your paired devices first and takes the app lock off last; if it is interrupted, LinkCtrl finishes it at the next start.

## v1.0.9 (2026-12-22)

The action tiles of a device no longer have empty space under their names, a file that couldn't be sent says why in plain words, a transfer you cancel is no longer shown as failed, and the last English messages are translated.

## v1.0.8 (2026-12-22)

Messages about a failed connection or a file that cannot be read or written no longer show the system's own text such as "Connection refused (os error 111)": they say what happened in plain words, in English, Dutch, French and German.

## v1.0.7 (2026-12-22)

Tapping the tab you are already on scrolls its page back to the top. Messages at the bottom of the screen wrap instead of being cut off. More automatic tests of pairing and file transfer.

## v1.0.6 (2026-12-18)

The app lock is harder to get around: it stays on when its settings file is removed, the wait after wrong PINs survives a restart, the app locks when the phone's screen locks, and Forgot PIN asks for the phone's password first. Messages appear above the tab bar. A newly paired computer can no longer read your messages and contacts, control the pointer, run your commands or use the clipboard until you switch that on for it (its page, Plugins). Computers you paired before keep their switches.

## v1.0.5 (2026-12-16)

Final review on a real phone: layout and text fixes (labels no longer cut off, in all four languages), lower idle CPU use where found, and screenshots for GNOME Software. Details in the commits.

## v1.0.4 (2026-12-15)

The floating tab bar sits lower: 12 px above the bottom edge instead of higher up, with lists, mini player, buttons and toasts moved along.

## v1.0.3 (2026-12-15)

Fixes from a security review and testing on a real phone: the app lock checks one PIN at a time (also for Enter on a keyboard), plus app-specific fixes listed in the commits.

## v1.0.2 (2026-12-15)

Works when installed from the Ctrl apk repository (in /usr) as well as with install.sh.

## v1.0.1 (2026-12-15)

Full review: memory leaks fixed, lower idle battery use, smoother scrolling with the Android blur, text grows with the system text size, no keyboard popping up on page open, a "Run in the background" switch where the app can run in the background, translations and dates in your language, and many smaller look and stability fixes.

## v1.0.0 (2026-12-14)

First release.
