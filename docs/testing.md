# Testing on a phone

Manual checks for the web app, and what they have found so far.

## Pixel & Bluetooth Check

On a Pixel, run the lock-screen check once on the built-in speaker and once on a paired Bluetooth speaker:
1. Start playback, lock the screen for at least 30 minutes, verify lock-screen Media Session controls appear and remain responsive.
2. Verify Bluetooth disconnect pauses playback safely instead of routing loudly to the phone speaker, and **Resume** fades back in smoothly.
3. Verify the Sleep Timer completes its 30-second fade-out while locked.
4. Record the Pixel model, Android and browser versions, output device, and any gaps or clicks.

### Pixel 10 Pro results, December 8, 2026

- The install prompt appeared immediately, installation succeeded, and the installed app opened normally.
- Faders and rotary controls moved smoothly. Preset Memory and light and dark modes looked good.
- Playback worked once a noise fader was raised. Bluetooth playback, disconnect and resume, and the Sleep Timer passed in the user's test.
- The Android and browser versions, Bluetooth device, 30-minute lock-screen run, lock-screen media controls, and whether the timer fade finished while locked were not recorded.

**Usability follow-up.** Pressing Power with the noise faders down sounded like playback had failed. Consider an on-panel hint such as “Raise a noise fader to hear playback” when the app is running with the mix at zero. Consider short help text for individual controls that also works on touch screens.

### Overnight Bluetooth playback, December 9, 2026

- Graham reported that Rainbow Noise played through the night on a Bluetooth speaker with the phone unplugged and the screen off, exceeding the 30-minute Bluetooth playback check.
- He heard one or two clicks and suspected the Bluetooth connection. The cause is unknown. The speaker model and Android and browser versions were not reported.
- Still to verify in a screen-off test are playback through the built-in speaker, lock-screen media controls, and the Sleep Timer fade-out.

### Screen-off playback fix, December 18, 2026

- Graham reported that with the Pixel 10 Pro unplugged and the screen off, the web app stopped playing and started again on unlock.
- The silent keepalive track was lengthened from 1 to 10 seconds (`c2e8de0`). Graham then reported that playback works and so do the lock-screen media controls.
- The length of the retest, output device, Android and browser versions, and the Sleep Timer fade while locked were not recorded.

### Overnight phone-speaker playback stop, December 23, 2026

- Graham reported that the installed web app stopped overnight on the Pixel 10 Pro using the built-in phone speaker on battery. This was the first time it had happened.
- It did not automatically resume on unlock; it appeared paused, and playback started again after pressing Play.
- The Android and browser versions, Chrome battery setting, exact stop time, and whether an update or notification occurred overnight were not recorded.
- Added a local playback event log (`log.mjs`, viewable under **About → Playback log**) to capture pause reasons, keepalive failures, visibility changes, and unclean exits on future overnight runs.
