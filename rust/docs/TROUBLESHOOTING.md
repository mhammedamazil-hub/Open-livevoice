# Troubleshooting

| Problem | What to do |
|---|---|
| "Google didn't accept that API key" | Copy the key again from [AI Studio](https://aistudio.google.com/app/apikey), and paste it again in Settings |
| "You've reached the free limit for now" | The free tier has limits. Yours are at <https://aistudio.google.com/rate-limit> |
| No picture in the browser | The page has to be on https or localhost, and the camera has to be allowed for it |
| "The camera is blocked" on a phone | Allow *Camera* and *Microphone* for Penlight in the phone's settings |
| No camera or microphone on a Mac | *System Settings → Privacy & Security → Camera* and *Microphone* |
| It does not notice that you interrupt it | Turn the volume down a little. At full volume a small loudspeaker distorts, and your voice cannot be told from its own |
| It stops in the middle of an answer | Update to 0.0.2 or later. If it still happens, use headphones, and please open an issue with the name of the phone |
| Marks land beside the thing | Hold the camera still while you ask, and say exactly which thing you mean. *Settings* must name a model for exact places |
| Android asks to scan the app, or says it might be harmful | See [below](#android-warns-about-the-app) |
| It ends when muted | Gemini hangs up after two minutes without sound or pictures |
| The key is not remembered on Linux | Install a keychain such as GNOME Keyring or KWallet |
| The build does not find ALSA, udev or clang | Install the libraries under [Prerequisites](BUILD.md#prerequisites) |
| `web/build.sh` asks for another wasm-bindgen | Its version has to match `Cargo.lock`. Install the one it names |
| More detail about an error | Start the desktop program with `RUST_LOG=debug` |

## Android warns about the app

Both warnings are about where the app comes from, not about something found in it.

- **"File might be harmful", from Chrome.** Chrome can say this about any `.apk` that does not come from a store. It says it
  less often if you have been on the page before that day and tap the link there yourself.
- **"App scan recommended", from Play Protect.** It has never seen this app before. *Scan app* sends it to Google and then
  installs it.

Nothing inside the app can switch these off. What does make them go away is a lasting signing key and a developer
account that Google has verified: [PLATFORMS.md](PLATFORMS.md#android-and-its-warnings).
