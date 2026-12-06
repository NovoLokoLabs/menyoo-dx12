# Short character speech

The local fork's R3 random speech shortcut and the existing menu's human speech
styles can select from a catalogue of the current character's own ambient voice
contexts. Animals keep their existing vocalization path. The game's ordinary
greet/provoke interactions and mission conversations are not replaced.

With v3.1.3, upstream owns the single R3 toggle, edge detection and cooldown.
Human R3/manual random speech routes through this catalogue; the old second
shortcut has been removed so a press cannot request two overlapping lines.
Stock human characters also use their own catalogue where available. Animal
R3 calls remain upstream's non-repeating animal selector. The upstream R3
toggle controls this path and R3 is inactive while the menu is open.

Prefer complete takes up to 5 seconds. With at least four short contexts for the
requested style, longer contexts are excluded. With fewer short choices, complete
contexts up to 12 seconds are allowed, while short choices remain preferred and
the last four requests are avoided where possible. No speech is cut off.

`voice-expansion/build_catalog.py` builds the local data file from SixNG's audio,
voice and bank-container indexes. It verifies each named wave's 29-bit hash, full
numbered take sequence, metadata take count and maximum duration. Incomplete take
sets, unknown durations, ambiguous banks and extended variation redirects are
excluded. The current catalogue contains 31,282 voice/context pairs across 643
voice profiles (255 different context labels), representing 36,607 measured takes.
30,241 pairs have all takes <=5s; 1,041 have all takes <=12s.

The optional `get_ped_ambient_voice_hash` RVA points to the engine helper used by
the audio-ped consistency path. Its Win64 ABI is `void(u32* output, CPed* ped)`;
the exact original prologue and component-getter call are checked before invoking
it on the simulation thread. Static signatures match the original executable and
both cached host images. The helper resolves explicit/default voice settings;
actual voice selection still requires in-game validation for each character.

An entry point accepting a request does not prove playback. The menu's Short
Speech row reports the request, speech detected afterward, or no playback detected
within 1.5s. This is a playback-state check, not proof of the exact take played.
Character changes cancel pending checks. Existing speech is not interrupted.

If the getter or a matching audited pool is unavailable, the existing speech path
is preserved. Its durations are unknown, and the status row states that clearly.
The catalogue does not create recordings missing from a character's bank or enable
scripted story lines that need a different playback mechanism.

Validation: focused selector and optional-RVA parser tests, static signature
checks on both cached host images, release build, and isolated DXGI/controller
loader smoke check. No title was launched for this change; listening and runtime
character-voice mapping tests remain pending.
